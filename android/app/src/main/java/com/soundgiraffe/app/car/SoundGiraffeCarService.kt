package com.soundgiraffe.app.car

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.car.app.CarAppService
import androidx.car.app.CarContext
import androidx.car.app.Screen
import androidx.car.app.Session
import androidx.car.app.model.Action
import androidx.car.app.model.CarIcon
import androidx.car.app.model.ItemList
import androidx.car.app.model.ListTemplate
import androidx.car.app.model.Row
import androidx.car.app.model.Template
import androidx.car.app.model.Toggle
import androidx.car.app.validation.HostValidator
import androidx.core.graphics.drawable.IconCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.soundgiraffe.app.R
import com.soundgiraffe.app.SoundGiraffeApplication
import com.soundgiraffe.app.data.LrcParser
import com.soundgiraffe.app.data.NowPlayingState
import com.soundgiraffe.app.data.SyncClient
import com.soundgiraffe.app.data.SyncConfig
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.data.formatDuration
import com.soundgiraffe.app.playback.PlaybackService
import com.soundgiraffe.app.ui.theme.SKIN_AUDACITY
import com.soundgiraffe.app.ui.theme.SKIN_CHROME
import com.soundgiraffe.app.ui.theme.SKIN_CUSTOM
import com.soundgiraffe.app.ui.theme.SKIN_FOLLOW_OS
import com.soundgiraffe.app.ui.theme.SKIN_WINAMP_CLASSIC
import com.soundgiraffe.app.ui.theme.SKIN_WINAMP_MIDNIGHT
import com.soundgiraffe.app.ui.theme.SKIN_XMMS
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.Executors

private const val LCD_WIDTH = 40
private const val SEEK_STEP_MS = 15_000L
private const val MAX_LIST_ITEMS = 100
private const val MAX_CAR_ARTWORK_BYTES = 2 * 1024 * 1024
private const val MAX_CAR_ICON_DIMENSION = 256
private const val MAX_CAR_ARTWORK_ROWS = 24
private const val MAX_SYNC_MESSAGE_CHARS = 160
private const val ARTWORK_INVALIDATE_DELAY_MS = 120L

/** Android Auto Car App service (MEDIA category). */
class SoundGiraffeCarService : CarAppService() {
    override fun createHostValidator(): HostValidator = HostValidator.ALLOW_ALL_HOSTS_VALIDATOR

    override fun onCreateSession(): Session = object : Session() {
        init {
            lifecycle.addObserver(LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_DESTROY) CarPlayback.release()
            })
        }

        override fun onCreateScreen(intent: Intent): Screen = CarHomeScreen(carContext)
    }
}

/** Shared MediaController for the car screens, released with the service lifecycle. */
internal object CarPlayback {
    private var future: ListenableFuture<MediaController>? = null

    fun controller(carContext: CarContext): MediaController? {
        if (future == null) {
            val token = SessionToken(carContext, ComponentName(carContext, PlaybackService::class.java))
            future = MediaController.Builder(carContext, token).buildAsync()
        }
        return future?.let { kotlin.runCatching { it.get() }.getOrNull() }
    }

    fun release() {
        future?.let { MediaController.releaseFuture(it) }
        future = null
    }

    fun playMediaUri(
        carContext: CarContext,
        uri: String,
        title: String,
        artist: String,
        mediaId: String = "",
        album: String = "",
        artwork: ByteArray? = null,
    ) {
        val ctrl = controller(carContext) ?: return
        ctrl.setMediaItem(
            mediaItem(
                uri = uri,
                title = title,
                artist = artist,
                mediaId = mediaId,
                album = album,
                artwork = artwork,
            ),
        )
        ctrl.prepare()
        ctrl.play()
    }

    fun playTracks(carContext: CarContext, tracks: List<Track>, startIndex: Int) {
        if (tracks.isEmpty()) return
        val ctrl = controller(carContext) ?: return
        val index = startIndex.coerceIn(0, tracks.lastIndex)
        val appContext = carContext.applicationContext
        val items = tracks.mapIndexed { i, track ->
            val artwork = if (i == index) {
                CarArtwork.loadBytes(appContext, track.uri, track.path)
            } else {
                null
            }
            mediaItem(
                uri = track.uri,
                title = track.title.ifBlank { "Untitled" },
                artist = track.artist,
                mediaId = track.id,
                album = track.album,
                artwork = artwork,
            )
        }
        ctrl.setMediaItems(items, index, 0L)
        ctrl.prepare()
        ctrl.play()
    }

    private fun mediaItem(
        uri: String,
        title: String,
        artist: String,
        mediaId: String,
        album: String,
        artwork: ByteArray?,
    ): MediaItem {
        val metadata = MediaMetadata.Builder()
            .setTitle(title.ifBlank { "SoundGiraffe" })
            .setArtist(artist)
            .setAlbumTitle(album)
            .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        if (artwork != null && artwork.isNotEmpty() && artwork.size <= MAX_CAR_ARTWORK_BYTES) {
            metadata.setArtworkData(artwork, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
        }
        return MediaItem.Builder()
            .setMediaId(mediaId)
            .setUri(uri)
            .setMediaMetadata(metadata.build())
            .build()
    }

    fun eqPreset(carContext: CarContext, preset: String) {
        val ctrl = controller(carContext) ?: return
        val args = android.os.Bundle().apply { putString("preset", preset) }
        ctrl.sendCustomCommand(SessionCommand(PlaybackService.EQ_PRESET_COMMAND, android.os.Bundle.EMPTY), args)
    }
}

/** Bounded embedded artwork reader plus a small decoded-icon cache for car rows. */
private object CarArtwork {
    private val icons = object : LinkedHashMap<String, CarIcon?>(32, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, CarIcon?>?): Boolean =
            size > 32
    }
    private val pending = HashSet<String>()
    private val pendingInvalidations = HashSet<Screen>()
    private val mainHandler = Handler(Looper.getMainLooper())
    private var invalidationScheduled = false
    private val executor = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "sg-car-artwork").apply { isDaemon = true }
    }

    fun requestIcon(
        screen: Screen,
        context: Context,
        uri: String,
        path: String,
        key: String,
    ): CarIcon? {
        val cacheKey = artworkKey(key, uri, path)
        if (cacheKey.isEmpty()) return null
        synchronized(icons) {
            if (icons.containsKey(cacheKey)) return icons[cacheKey]
        }
        val shouldLoad = synchronized(pending) { pending.add(cacheKey) }
        if (!shouldLoad) return null
        val appContext = context.applicationContext
        executor.execute {
            var icon: CarIcon? = null
            try {
                val bytes = loadEmbeddedBytes(appContext, uri, path)
                if (bytes != null) icon = decodeIcon(bytes)
            } catch (_: Exception) {
            } finally {
                synchronized(icons) { icons[cacheKey] = icon }
                synchronized(pending) { pending.remove(cacheKey) }
            }
            if (icon != null) scheduleInvalidate(screen)
        }
        return null
    }

    fun iconFromBytes(bytes: ByteArray?): CarIcon? {
        if (bytes == null || bytes.isEmpty() || bytes.size > MAX_CAR_ARTWORK_BYTES) return null
        return decodeIcon(bytes)
    }

    fun loadBytes(context: Context, uri: String, path: String): ByteArray? =
        loadEmbeddedBytes(context.applicationContext, uri, path)

    private fun artworkKey(key: String, uri: String, path: String): String = when {
        key.isNotBlank() -> "id:$key"
        uri.isNotBlank() -> "uri:$uri"
        path.isNotBlank() -> "path:$path"
        else -> ""
    }

    private fun loadEmbeddedBytes(context: Context, uri: String, path: String): ByteArray? {
        if (uri.startsWith("content://", ignoreCase = true) ||
            uri.startsWith("file://", ignoreCase = true)
        ) {
            readEmbedded { it.setDataSource(context, Uri.parse(uri)) }?.let { return it }
        }
        if (uri.startsWith("file://", ignoreCase = true)) {
            val filePath = Uri.parse(uri).path
            if (!filePath.isNullOrBlank()) {
                readEmbedded { it.setDataSource(filePath) }?.let { return it }
            }
        }
        if (path.isNotBlank()) {
            readEmbedded { it.setDataSource(path) }?.let { return it }
        }
        if (uri.isNotBlank() && !isRemoteUri(uri) &&
            !uri.startsWith("content://", ignoreCase = true) &&
            !uri.startsWith("file://", ignoreCase = true)
        ) {
            readEmbedded { it.setDataSource(uri) }?.let { return it }
        }
        return null
    }

    private fun readEmbedded(open: (MediaMetadataRetriever) -> Unit): ByteArray? {
        val retriever = MediaMetadataRetriever()
        return try {
            open(retriever)
            val bytes = retriever.embeddedPicture ?: return null
            if (bytes.isEmpty() || bytes.size > MAX_CAR_ARTWORK_BYTES) null else bytes
        } catch (_: Exception) {
            null
        } finally {
            try {
                retriever.release()
            } catch (_: Exception) {
            }
        }
    }

    private fun decodeIcon(bytes: ByteArray): CarIcon? {
        if (bytes.isEmpty() || bytes.size > MAX_CAR_ARTWORK_BYTES) return null
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
            var sample = 1
            while (bounds.outWidth / sample > MAX_CAR_ICON_DIMENSION ||
                bounds.outHeight / sample > MAX_CAR_ICON_DIMENSION
            ) {
                sample *= 2
            }
            val options = BitmapFactory.Options().apply { inSampleSize = sample }
            val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: return null
            CarIcon.Builder(IconCompat.createWithBitmap(bitmap)).build()
        } catch (_: Exception) {
            null
        }
    }

    private fun scheduleInvalidate(screen: Screen) {
        synchronized(pendingInvalidations) {
            pendingInvalidations.add(screen)
            if (invalidationScheduled) return
            invalidationScheduled = true
        }
        mainHandler.postDelayed({
            val targets = synchronized(pendingInvalidations) {
                invalidationScheduled = false
                pendingInvalidations.toList().also { pendingInvalidations.clear() }
            }
            for (target in targets) {
                if (target.lifecycle.currentState.isAtLeast(Lifecycle.State.CREATED)) {
                    runCatching { target.invalidate() }
                }
            }
        }, ARTWORK_INVALIDATE_DELAY_MS)
    }
}

private fun isRemoteUri(uri: String): Boolean =
    uri.startsWith("http://", ignoreCase = true) ||
        uri.startsWith("https://", ignoreCase = true)

/** Car App 1.4.0 has no Header background color setter; the skin banner carries the chrome palette. */
private data class CarSkin(val label: String, val chromeHex: String, val lcdHex: String)

private fun carSkin(carContext: CarContext): CarSkin {
    val repo = (carContext.applicationContext as SoundGiraffeApplication).repository
    val mode = repo.skinMode().trim().uppercase().replace('-', '_')
    val custom = repo.customSkin()
    return when (mode) {
        SKIN_CHROME -> CarSkin("Chrome", "#6E727A", "#5BEB5B")
        SKIN_WINAMP_CLASSIC -> CarSkin("Winamp Classic", "#B8B8B8", "#00FF00")
        SKIN_WINAMP_MIDNIGHT -> CarSkin("Winamp Midnight", "#2E3540", "#62F2A2")
        SKIN_XMMS -> CarSkin("XMMS", "#3D464D", "#33FF66")
        SKIN_AUDACITY -> CarSkin("Audacity", "#D9DDE3", "#5CE65C")
        SKIN_CUSTOM -> CarSkin(custom.name, custom.chrome, custom.lcd_fg)
        else -> CarSkin("Modern", "#6E727A", "#5BEB5B")
    }
}

private val CAR_SKIN_CYCLE = listOf(
    SKIN_FOLLOW_OS,
    SKIN_CHROME,
    SKIN_WINAMP_CLASSIC,
    SKIN_WINAMP_MIDNIGHT,
    SKIN_XMMS,
    SKIN_AUDACITY,
)

private fun cycleCarSkin(carContext: CarContext) {
    val repo = (carContext.applicationContext as SoundGiraffeApplication).repository
    val mode = repo.skinMode().trim().uppercase().replace('-', '_')
    val next = CAR_SKIN_CYCLE[(CAR_SKIN_CYCLE.indexOf(mode) + 1) % CAR_SKIN_CYCLE.size]
    repo.setSkinMode(next)
}

private fun Screen.skinBanner(): Row {
    val skin = carSkin(carContext)
    return Row.Builder()
        .setTitle("Skin: ${skin.label}  [chrome ${skin.chromeHex} | LCD ${skin.lcdHex}]")
        .setOnClickListener {
            cycleCarSkin(carContext)
            invalidate()
        }
        .build()
}

private fun lcdBanner(title: String, artist: String = ""): String {
    val text = listOf(title.ifBlank { "SoundGiraffe" }, artist).filter { it.isNotBlank() }.joinToString(" - ")
    return "[${text.take(LCD_WIDTH).padEnd(LCD_WIDTH)}]"
}

private fun lcdStatus(
    playing: Boolean,
    positionMs: Long,
    durationMs: Long,
    shuffle: Boolean,
    repeatMode: Int,
): String {
    val state = if (playing) "PLAY" else "PAUSE"
    val time = if (durationMs > 0) {
        "${formatDuration(positionMs.coerceAtLeast(0))}/${formatDuration(durationMs)}"
    } else {
        formatDuration(positionMs.coerceAtLeast(0))
    }
    val repeat = repeatLabel(repeatMode)
    return "[$state  $time  SHUFFLE:${if (shuffle) "ON" else "OFF"}  $repeat]"
}

private fun repeatLabel(repeatMode: Int): String = when (repeatMode) {
    Player.REPEAT_MODE_ONE -> "REPEAT 1"
    Player.REPEAT_MODE_ALL -> "REPEAT ALL"
    else -> "REPEAT OFF"
}

internal fun lyricDisplayLines(
    lyrics: String?,
    maxRows: Int,
    maxLineChars: Int = 72,
): List<String> {
    if (lyrics.isNullOrBlank() || maxRows <= 0) return emptyList()
    val safeChars = maxLineChars.coerceAtLeast(16)
    val out = ArrayList<String>()
    for (rawLine in LrcParser.plainText(lyrics).lineSequence()) {
        val clean = rawLine.trim().replace(Regex("\\s+"), " ")
        if (clean.isEmpty()) continue
        for (chunk in wrapLyricLine(clean, safeChars)) {
            if (out.size >= maxRows) return out
            if (chunk.isNotEmpty()) out.add(chunk)
        }
    }
    return out
}

private fun wrapLyricLine(line: String, maxChars: Int): List<String> {
    if (line.length <= maxChars) return listOf(line)
    val out = ArrayList<String>()
    var start = 0
    while (start < line.length) {
        var end = minOf(start + maxChars, line.length)
        if (end < line.length) {
            val space = line.lastIndexOf(' ', end)
            if (space > start) end = space
        }
        val chunk = line.substring(start, end).trim()
        if (chunk.isNotEmpty()) out.add(chunk)
        val next = if (end > start) end else end + 1
        start = next
        while (start < line.length && line[start] == ' ') start++
    }
    return out
}

internal fun syncConfigProblem(config: SyncConfig): String? = when {
    config.host.isBlank() -> "Sync not configured: set the desktop host in the app"
    config.port !in 1..65535 -> "Sync not configured: invalid port ${config.port}"
    config.token.isBlank() -> "Sync not configured: set the desktop token in the app"
    else -> null
}

internal fun syncStatusSummary(config: SyncConfig): String {
    val host = config.host.trim().ifBlank { "not set" }.take(80)
    val token = if (config.token.isBlank()) "token missing" else "token configured"
    return "Host: $host · Port: ${config.port} · $token"
}

internal class CarHomeScreen(carContext: CarContext) : Screen(carContext) {
    override fun onGetTemplate(): Template {
        val list = ItemList.Builder()
            .addItem(Row.Builder().setTitle(lcdBanner(carContext.getString(R.string.car_app_name), "MAIN MENU")).build())
            .addItem(skinBanner())
            .addItem(
                Row.Builder().setTitle(carContext.getString(R.string.car_pick_library))
                    .setOnClickListener { screenManager.push(CarLibraryScreen(carContext)) }.build(),
            )
            .addItem(
                Row.Builder().setTitle("Playlists")
                    .setOnClickListener { screenManager.push(CarPlaylistsScreen(carContext)) }.build(),
            )
            .addItem(
                Row.Builder().setTitle(carContext.getString(R.string.car_radio))
                    .setOnClickListener { screenManager.push(CarRadioScreen(carContext)) }.build(),
            )
            .addItem(
                Row.Builder().setTitle(carContext.getString(R.string.car_now_playing))
                    .setOnClickListener { screenManager.push(CarNowPlayingScreen(carContext)) }.build(),
            )
            .addItem(
                Row.Builder().setTitle(carContext.getString(R.string.car_settings))
                    .setOnClickListener { screenManager.push(CarSettingsScreen(carContext)) }.build(),
            )
            .build()
        return ListTemplate.Builder()
            .setTitle(carContext.getString(R.string.car_app_name))
            .setHeaderAction(Action.APP_ICON)
            .setSingleList(list)
            .build()
    }
}

internal class CarLibraryScreen(carContext: CarContext) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository

    override fun onGetTemplate(): Template {
        val tracks = repo.loadLocalTracks()
        val list = ItemList.Builder()
            .addItem(skinBanner())
        if (tracks.isEmpty()) {
            list.addItem(Row.Builder().setTitle(carContext.getString(R.string.empty_library)).build())
        } else {
            tracks.take(MAX_LIST_ITEMS - 1).forEachIndexed { index, t ->
                val row = Row.Builder()
                    .setTitle(lcdBanner(t.title.ifBlank { "Untitled" }, t.artist))
                    .addText(
                        listOf(t.artist, t.album)
                            .filter { it.isNotBlank() }
                            .joinToString(" — ")
                            .ifBlank { "Unknown track" },
                    )
                    .setOnClickListener {
                        val artwork = CarArtwork.loadBytes(carContext, t.uri, t.path)
                        CarPlayback.playMediaUri(
                            carContext,
                            t.uri,
                            t.title,
                            t.artist,
                            t.id,
                            t.album,
                            artwork,
                        )
                        screenManager.push(CarNowPlayingScreen(carContext))
                    }
                val icon = if (index < MAX_CAR_ARTWORK_ROWS) {
                    CarArtwork.requestIcon(this, carContext, t.uri, t.path, t.id)
                } else {
                    null
                }
                if (icon != null) row.setImage(icon)
                list.addItem(row.build())
            }
        }
        return ListTemplate.Builder()
            .setTitle(carContext.getString(R.string.nav_library))
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarPlaylistsScreen(carContext: CarContext) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository

    override fun onGetTemplate(): Template {
        val playlists = repo.playlists()
        val list = ItemList.Builder().addItem(skinBanner())
        if (playlists.isEmpty()) {
            list.addItem(
                Row.Builder()
                    .setTitle("No playlists")
                    .addText("Create playlists in SoundGiraffe or sync them from the desktop.")
                    .build(),
            )
        } else {
            playlists.take(MAX_LIST_ITEMS - 1).forEach { playlist ->
                val name = playlist.name.ifBlank { "Playlist" }
                list.addItem(
                    Row.Builder()
                        .setTitle(lcdBanner(name, "${playlist.trackIds.size} tracks"))
                        .addText(
                            if (playlist.auto) "Auto playlist · ${playlist.trackIds.size} tracks"
                            else "${playlist.trackIds.size} tracks",
                        )
                        .setOnClickListener {
                            screenManager.push(CarPlaylistScreen(carContext, playlist.id))
                        }
                        .build(),
                )
            }
        }
        return ListTemplate.Builder()
            .setTitle("Playlists")
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarPlaylistScreen(
    carContext: CarContext,
    private val playlistId: String,
) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository

    override fun onGetTemplate(): Template {
        val playlist = repo.playlists().firstOrNull { it.id == playlistId }
        val playlistName = playlist?.name?.ifBlank { "Playlist" } ?: "Playlist"
        val tracksById = repo.loadLocalTracks().associateBy { it.id }
        val tracks = playlist?.trackIds?.mapNotNull { tracksById[it] } ?: emptyList()
        val list = ItemList.Builder().addItem(skinBanner())
        if (tracks.isEmpty()) {
            list.addItem(
                Row.Builder()
                    .setTitle("No tracks in this playlist")
                    .addText("Tracks may be missing or not yet synced.")
                    .build(),
            )
        } else {
            tracks.take(MAX_LIST_ITEMS - 1).forEachIndexed { index, track ->
                val row = Row.Builder()
                    .setTitle(lcdBanner(track.title.ifBlank { "Untitled" }, track.artist))
                    .addText(
                        listOf(track.artist, track.album)
                            .filter { it.isNotBlank() }
                            .joinToString(" — ")
                            .ifBlank { playlistName },
                    )
                    .setOnClickListener {
                        CarPlayback.playTracks(carContext, tracks, index)
                        screenManager.push(CarNowPlayingScreen(carContext))
                    }
                val icon = if (index < MAX_CAR_ARTWORK_ROWS) {
                    CarArtwork.requestIcon(this, carContext, track.uri, track.path, track.id)
                } else {
                    null
                }
                if (icon != null) row.setImage(icon)
                list.addItem(row.build())
            }
        }
        return ListTemplate.Builder()
            .setTitle(playlistName)
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarRadioScreen(carContext: CarContext) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository
    private val favorites get() = repo.radioFavorites()

    override fun onGetTemplate(): Template {
        val list = ItemList.Builder().addItem(skinBanner())
        repo.radioStations().take(MAX_LIST_ITEMS - 1).forEach { s ->
            val star = if (s.id in favorites) "★ " else ""
            val genre = s.genre.ifBlank { "Web Radio" }
            list.addItem(
                Row.Builder()
                    .setTitle(lcdBanner("$star${s.name.ifBlank { "Radio" }}", genre))
                    .addText(genre)
                    .setOnClickListener {
                        CarPlayback.playMediaUri(carContext, s.url, s.name, genre, s.id)
                        screenManager.push(CarNowPlayingScreen(carContext))
                    }
                    .setToggle(
                        Toggle.Builder { _ ->
                            repo.toggleRadioFavorite(s.id)
                            invalidate()
                        }.setChecked(s.id in favorites).build(),
                    )
                    .build(),
            )
        }
        return ListTemplate.Builder()
            .setTitle(carContext.getString(R.string.nav_radio))
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarNowPlayingScreen(carContext: CarContext) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository

    override fun onGetTemplate(): Template {
        val ctrl = CarPlayback.controller(carContext)
        val item = ctrl?.currentMediaItem
        val metadata = item?.mediaMetadata
        val title = metadata?.title?.toString().orEmpty()
        val artist = metadata?.artist?.toString().orEmpty()
        val album = metadata?.albumTitle?.toString().orEmpty()
        val playing = ctrl?.isPlaying == true
        val position = ctrl?.currentPosition ?: 0L
        val duration = ctrl?.duration ?: 0L
        val shuffle = ctrl?.shuffleModeEnabled == true
        val repeatMode = ctrl?.repeatMode ?: Player.REPEAT_MODE_OFF
        val durationText = if (duration > 0) formatDuration(duration) else "LIVE"

        val artworkIcon = CarArtwork.iconFromBytes(metadata?.artworkData)
            ?: item?.localConfiguration?.uri?.let { uri ->
                CarArtwork.requestIcon(
                    this,
                    carContext,
                    uri.toString(),
                    "",
                    item.mediaId,
                )
            }

        val list = ItemList.Builder()
        val infoRow = Row.Builder()
            .setTitle(lcdBanner(title.ifBlank { "Nothing playing" }, artist))
            .addText(lcdStatus(playing, position, duration, shuffle, repeatMode))
        if (artworkIcon != null) infoRow.setImage(artworkIcon)
        list.addItem(infoRow.build())
        val detailText = listOf(title, artist, album)
            .filter { it.isNotBlank() }
            .joinToString(" — ")
            .ifBlank { "No track loaded" }
        list.addItem(
            Row.Builder()
                .setTitle("Position: ${formatDuration(position.coerceAtLeast(0))} / $durationText")
                .addText(detailText)
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle("Lyrics")
                .addText(if (title.isBlank()) "Nothing playing" else "Show lyrics for ${title.take(60)}")
                .setOnClickListener {
                    val durationSec = (duration.coerceAtLeast(0L) / 1000L)
                        .coerceAtMost(Int.MAX_VALUE.toLong())
                        .toInt()
                    screenManager.push(
                        CarLyricsScreen(carContext, title, artist, album, durationSec),
                    )
                }
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle(if (playing) "Pause" else "Play")
                .setOnClickListener {
                    if (playing) ctrl?.pause() else ctrl?.play()
                    invalidate()
                }
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle("Seek back 15s")
                .setOnClickListener {
                    ctrl?.let { it.seekTo((it.currentPosition - SEEK_STEP_MS).coerceAtLeast(0L)) }
                    invalidate()
                }
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle("Seek forward 15s")
                .setOnClickListener {
                    ctrl?.let {
                        val target = it.currentPosition + SEEK_STEP_MS
                        it.seekTo(if (it.duration > 0) target.coerceAtMost(it.duration) else target)
                    }
                    invalidate()
                }.build(),
        )
        list.addItem(Row.Builder().setTitle("Previous").setOnClickListener { ctrl?.seekToPrevious(); invalidate() }.build())
        list.addItem(Row.Builder().setTitle("Next").setOnClickListener { ctrl?.seekToNext(); invalidate() }.build())
        list.addItem(
            Row.Builder()
                .setTitle("Shuffle: ${if (shuffle) "ON" else "OFF"}")
                .setOnClickListener {
                    ctrl?.let { it.shuffleModeEnabled = !shuffle }
                    invalidate()
                }
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle("Repeat: ${repeatLabel(repeatMode)}")
                .setOnClickListener {
                    ctrl?.let {
                        it.repeatMode = when (it.repeatMode) {
                            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
                            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
                            else -> Player.REPEAT_MODE_OFF
                        }
                    }
                    invalidate()
                }
                .build(),
        )

        val trackId = item?.mediaId.orEmpty()
        if (trackId.isNotBlank()) {
            val rating = repo.ratingOf(trackId)
            list.addItem(
                Row.Builder()
                    .setTitle("Favorite")
                    .addText(if (rating == 5) "Rated 5 stars" else "Tap to rate 5 stars")
                    .setToggle(
                        Toggle.Builder { checked ->
                            repo.setRating(trackId, if (checked) 5 else 0)
                            invalidate()
                        }.setChecked(rating == 5).build(),
                    )
                    .build(),
            )
            for (stars in 1..5) {
                val starsText = "★".repeat(stars) + "☆".repeat(5 - stars)
                list.addItem(
                    Row.Builder()
                        .setTitle("$starsText  Rate $stars")
                        .addText(if (rating == stars) "Current rating: $stars / 5 (tap to clear)" else "Set rating to $stars / 5")
                        .setOnClickListener {
                            repo.setRating(trackId, if (rating == stars) 0 else stars)
                            invalidate()
                        }
                        .build(),
                )
            }
        }
        list.addItem(skinBanner())
        return ListTemplate.Builder()
            .setTitle(carContext.getString(R.string.car_now_playing))
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarLyricsScreen(
    carContext: CarContext,
    private val trackTitle: String,
    private val trackArtist: String,
    private val trackAlbum: String,
    private val durationSec: Int,
) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var lyrics: String? = null
    private var loading = false
    private var failed = false

    init {
        lifecycle.addObserver(LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_DESTROY) scope.cancel()
        })
        fetchLyrics()
    }

    private fun fetchLyrics() {
        if (loading) return
        if (trackTitle.isBlank()) {
            failed = true
            return
        }
        loading = true
        failed = false
        val artist = trackArtist
        val title = trackTitle
        val album = trackAlbum
        val duration = durationSec
        scope.launch {
            val fetched = withContext(Dispatchers.IO) {
                runCatching { repo.fetchLyrics(artist, title, album, duration) }.getOrNull()
            }
            lyrics = fetched
            loading = false
            failed = fetched.isNullOrBlank()
            invalidate()
        }
    }

    override fun onGetTemplate(): Template {
        val list = ItemList.Builder()
        val header = Row.Builder().setTitle(lcdBanner(trackTitle.ifBlank { "Lyrics" }, trackArtist))
        val subtitle = listOf(trackArtist, trackAlbum)
            .filter { it.isNotBlank() }
            .joinToString(" — ")
        if (subtitle.isNotBlank()) header.addText(subtitle)
        list.addItem(header.build())
        list.addItem(skinBanner())
        when {
            trackTitle.isBlank() -> list.addItem(
                Row.Builder()
                    .setTitle("Nothing playing")
                    .addText("Play a track to look up lyrics.")
                    .build(),
            )
            loading -> list.addItem(
                Row.Builder()
                    .setTitle("Loading lyrics…")
                    .addText("Searching LRCLIB for ${trackTitle.take(60)}")
                    .build(),
            )
            failed || lyrics.isNullOrBlank() -> list.addItem(
                Row.Builder()
                    .setTitle("No lyrics found")
                    .addText("Tap to retry")
                    .setOnClickListener {
                        fetchLyrics()
                        invalidate()
                    }
                    .build(),
            )
            else -> {
                val lines = lyricDisplayLines(lyrics, MAX_LIST_ITEMS - 2)
                if (lines.isEmpty()) {
                    list.addItem(Row.Builder().setTitle("No lyrics found").build())
                } else {
                    for (line in lines) {
                        list.addItem(Row.Builder().setTitle(line).build())
                    }
                }
            }
        }
        return ListTemplate.Builder()
            .setTitle("Lyrics")
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}

internal class CarSettingsScreen(carContext: CarContext) : Screen(carContext) {
    private val repo get() = (carContext.applicationContext as SoundGiraffeApplication).repository
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var syncBusy = false
    private var syncMessage = ""

    init {
        lifecycle.addObserver(LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_DESTROY) scope.cancel()
        })
    }

    private fun runSync(action: String, block: (SyncClient) -> String) {
        if (syncBusy) return
        val config = repo.syncConfig()
        val problem = syncConfigProblem(config)
        if (problem != null) {
            syncMessage = problem
            invalidate()
            return
        }
        syncBusy = true
        syncMessage = "$action…"
        invalidate()
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching { block(SyncClient(config)) }
            }
            syncBusy = false
            syncMessage = result.fold(
                onSuccess = { it.take(MAX_SYNC_MESSAGE_CHARS) },
                onFailure = { error ->
                    val reason = error.message?.takeIf { it.isNotBlank() }
                        ?: error.javaClass.simpleName
                    "$action failed: ${reason.take(MAX_SYNC_MESSAGE_CHARS - action.length - 10)}"
                },
            )
            invalidate()
        }
    }

    private fun pushNowPlaying() {
        if (syncBusy) return
        val config = repo.syncConfig()
        val problem = syncConfigProblem(config)
        if (problem != null) {
            syncMessage = problem
            invalidate()
            return
        }
        val ctrl = CarPlayback.controller(carContext)
        val item = ctrl?.currentMediaItem
        val metadata = item?.mediaMetadata
        val title = metadata?.title?.toString().orEmpty().trim()
        if (title.isBlank()) {
            syncMessage = "Nothing playing to push"
            invalidate()
            return
        }
        val state = NowPlayingState(
            trackId = item?.mediaId.orEmpty(),
            title = title,
            artist = metadata?.artist?.toString().orEmpty(),
            album = metadata?.albumTitle?.toString().orEmpty(),
            positionMs = ctrl?.currentPosition ?: 0L,
            durationMs = (ctrl?.duration ?: 0L).coerceAtLeast(0L),
            playing = ctrl?.isPlaying == true,
            source = "android_auto",
        )
        runSync("Push Now Playing") { client ->
            val response = client.pushNowPlaying(state)
            val status = response.optString("status").ifBlank { "ok" }
            "Pushed \"${title.take(60)}\" ($status)"
        }
    }

    override fun onGetTemplate(): Template {
        val list = ItemList.Builder().addItem(skinBanner())
        for (preset in listOf(
            "Flat", "Rock", "Pop", "Jazz", "Classical", "Bass Boost", "Vocal", "Electronic",
        )) {
            list.addItem(
                Row.Builder().setTitle("Equalizer: $preset")
                    .setOnClickListener { CarPlayback.eqPreset(carContext, preset) }
                    .build(),
            )
        }
        list.addItem(
            Row.Builder().setTitle("Skin: ${carSkin(carContext).label}")
                .addText("Tap to cycle: ${CAR_SKIN_CYCLE.joinToString(" → ")}")
                .setOnClickListener {
                    cycleCarSkin(carContext)
                    invalidate()
                }
                .build(),
        )
        val statusRow = Row.Builder()
            .setTitle("Sync Status")
            .addText(syncStatusSummary(repo.syncConfig()))
        if (syncMessage.isNotBlank()) {
            statusRow.addText(syncMessage.take(MAX_SYNC_MESSAGE_CHARS))
        }
        list.addItem(statusRow.build())
        list.addItem(
            Row.Builder()
                .setTitle("Push Now Playing")
                .addText(if (syncBusy) "Sync in progress…" else "Send current track to desktop")
                .setEnabled(!syncBusy)
                .setOnClickListener { pushNowPlaying() }
                .build(),
        )
        list.addItem(
            Row.Builder()
                .setTitle("Sync Library")
                .addText(if (syncBusy) "Sync in progress…" else "Pull library, playlists, radio and skins")
                .setEnabled(!syncBusy)
                .setOnClickListener {
                    runSync("Sync Library") { client ->
                        val payload = client.fetchLibrary()
                        repo.applySyncPayload(payload)
                        "Synced ${payload.tracks.size} tracks, ${payload.playlists.size} playlists, " +
                            "${payload.radio.size} stations"
                    }
                }
                .build(),
        )
        return ListTemplate.Builder()
            .setTitle(carContext.getString(R.string.car_settings))
            .setHeaderAction(Action.BACK)
            .setSingleList(list.build())
            .build()
    }
}
