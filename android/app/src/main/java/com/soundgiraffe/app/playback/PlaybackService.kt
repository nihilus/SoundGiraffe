package com.soundgiraffe.app.playback

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.Timeline
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaLibraryService.LibraryParams
import androidx.media3.session.MediaLibraryService.MediaLibrarySession
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.soundgiraffe.app.MainActivity
import com.soundgiraffe.app.SoundGiraffeApplication
import com.soundgiraffe.app.data.AudioEffects
import com.soundgiraffe.app.data.AudioVisualizer
import com.soundgiraffe.app.data.LastFmClient
import com.soundgiraffe.app.data.LastFmStore
import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.ReplayGain
import com.soundgiraffe.app.data.ScrobbleEntry
import com.soundgiraffe.app.data.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.abs
import org.json.JSONArray
import org.json.JSONObject

/** Media3 playback service: local files, web radio, Android Auto browse tree,
 *  equalizer / bass boost and notification controls. */
class PlaybackService : MediaLibraryService() {
    private lateinit var player: ExoPlayer
    private var session: MediaLibrarySession? = null
    private val audioEffects = AudioEffects()
    private var effectsSessionId: Int = 0
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var persistenceJob: Job? = null
    private var scrobbleJob: Job? = null
    private var flushJob: Job? = null
    private var crossfadeJob: Job? = null
    private var sleepTimerJob: Job? = null
    private var scrobbledForCurrentTrack = false
    private var lastNowPlayingKey: String? = null
    private var visualizerSessionId: Int = 0
    private var baseVolume: Float = 1f
    private var rampActive: Boolean = false
    private var lastRampVolume: Float = -1f
    private var programmaticVolume: Float = -1f
    private var replayGainLinear: Float = 1f
    private var replayGainKey: String? = null
    private var replayGainLoadingKey: String? = null
    private var replayGainLookupJob: Job? = null
    private var gaplessEnabled: Boolean = true

    private val prefs by lazy { getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE) }
    private val repo get() = (application as SoundGiraffeApplication).repository

    companion object {
        const val ROOT_ID = "root"
        const val TRACKS_ID = "tracks"
        const val PLAYLISTS_ID = "playlists"
        const val RADIO_ID = "radio"
        const val EQ_PRESET_COMMAND = "com.soundgiraffe.app.EQ_PRESET"
        const val EQ_BAND_COMMAND = "com.soundgiraffe.app.EQ_BAND"
        const val BASS_BOOST_COMMAND = "com.soundgiraffe.app.BASS_BOOST"
        const val PREAMP_CMD = "com.soundgiraffe.app.PREAMP"
        const val REVERB_CMD = "com.soundgiraffe.app.REVERB"
        const val COMPRESSOR_CMD = "com.soundgiraffe.app.COMPRESSOR"
        const val NORMALIZE_CMD = "com.soundgiraffe.app.NORMALIZE"
        const val BALANCE_CMD = "com.soundgiraffe.app.BALANCE"
        const val CROSSFADE_CMD = "com.soundgiraffe.app.CROSSFADE"
        const val SLEEP_TIMER_CMD = "com.soundgiraffe.app.SLEEP_TIMER"
        const val PREAMP_COMMAND = PREAMP_CMD
        const val REVERB_COMMAND = REVERB_CMD
        const val COMPRESSOR_COMMAND = COMPRESSOR_CMD
        const val NORMALIZE_COMMAND = NORMALIZE_CMD
        const val BALANCE_COMMAND = BALANCE_CMD
        const val CROSSFADE_COMMAND = CROSSFADE_CMD
        const val SLEEP_TIMER_COMMAND = SLEEP_TIMER_CMD
        const val PREF_GAPLESS_ENABLED = "gapless_enabled"
        private const val PREFS_NAME = AudioEffects.PREFS_NAME
        private const val KEY_QUEUE_STATE = "playback_queue_state"
        private const val PERSIST_INTERVAL_MS = 2_000L
        private const val SCROBBLE_POLL_INTERVAL_MS = 3_000L
        private const val CROSSFADE_TICK_MS = 50L
        private const val MAX_SLEEP_TIMER_MINUTES = 24 * 60
    }

    override fun onCreate() {
        super.onCreate()
        gaplessEnabled = prefs.getBoolean(PREF_GAPLESS_ENABLED, true)
        // ExoPlayer's PCM renderers play adjacent queue items gaplessly; a larger
        // max buffer keeps the next item prepared when gapless mode is enabled.
        val loadControl = DefaultLoadControl.Builder()
            .setBufferDurationsMs(
                50_000,
                if (gaplessEnabled) 75_000 else 50_000,
                2_500,
                5_000,
            )
            .build()
        player = ExoPlayer.Builder(this)
            .setLoadControl(loadControl)
            .setHandleAudioBecomingNoisy(true)
            .build()
        loadAudioEffectPrefs()
        syncAudioVisualizer()
        restoreSavedQueue()
        val callback = object : MediaLibrarySession.Callback {
            override fun onGetLibraryRoot(
                session: MediaLibrarySession,
                browser: MediaSession.ControllerInfo,
                params: LibraryParams?,
            ): ListenableFuture<LibraryResult<MediaItem>> =
                Futures.immediateFuture(
                    LibraryResult.ofItem(
                        MediaItem.Builder()
                            .setMediaId(ROOT_ID)
                            .setMediaMetadata(
                                MediaMetadata.Builder()
                                    .setTitle(getString(com.soundgiraffe.app.R.string.app_name))
                                    .setIsBrowsable(true)
                                    .setIsPlayable(false)
                                    .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                                    .build(),
                            )
                            .build(),
                        params,
                    ),
                )

            override fun onGetChildren(
                session: MediaLibrarySession,
                browser: MediaSession.ControllerInfo,
                parentId: String,
                page: Int,
                pageSize: Int,
                params: LibraryParams?,
            ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
                val items = when (parentId) {
                    ROOT_ID -> listOf(
                        browsable(TRACKS_ID, "Tracks"),
                        browsable(PLAYLISTS_ID, "Playlists"),
                        browsable(RADIO_ID, "Web Radio"),
                    )
                    TRACKS_ID -> repo.loadLocalTracks().map { it.toMediaItem() }
                    PLAYLISTS_ID -> repo.playlists().map { browsable("playlist:${it.id}", it.name) }
                    RADIO_ID -> repo.radioStations().map { it.toMediaItem() }
                    else -> {
                        if (parentId.startsWith("playlist:")) {
                            val id = parentId.removePrefix("playlist:")
                            val ids = repo.playlists().firstOrNull { it.id == id }?.trackIds.orEmpty()
                            repo.loadLocalTracks().filter { it.id in ids }.map { it.toMediaItem() }
                        } else emptyList()
                    }
                }
                return Futures.immediateFuture(LibraryResult.ofItemList(items, params))
            }

            override fun onGetItem(
                session: MediaLibrarySession,
                browser: MediaSession.ControllerInfo,
                mediaId: String,
            ): ListenableFuture<LibraryResult<MediaItem>> {
                val track = repo.loadLocalTracks().firstOrNull { it.id == mediaId }
                val station = repo.radioStations().firstOrNull { it.id == mediaId }
                val item = track?.toMediaItem() ?: station?.toMediaItem()
                return Futures.immediateFuture(
                    if (item != null) LibraryResult.ofItem(item, null)
                    else LibraryResult.ofError(LibraryResult.RESULT_ERROR_BAD_VALUE),
                )
            }

            override fun onSearch(
                session: MediaLibrarySession,
                browser: MediaSession.ControllerInfo,
                query: String,
                params: LibraryParams?,
            ): ListenableFuture<LibraryResult<Void>> {
                val q = query.trim().lowercase()
                val results = repo.loadLocalTracks().filter { t ->
                    listOf(t.title, t.artist, t.album, t.genre).any { it.lowercase().contains(q) }
                }.map { it.toMediaItem() }
                session.notifySearchResultChanged(browser, query, results.size, params)
                return Futures.immediateFuture(LibraryResult.ofVoid())
            }

            override fun onGetSearchResult(
                session: MediaLibrarySession,
                browser: MediaSession.ControllerInfo,
                query: String,
                page: Int,
                pageSize: Int,
                params: LibraryParams?,
            ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
                val q = query.trim().lowercase()
                val results = repo.loadLocalTracks().filter { t ->
                    listOf(t.title, t.artist, t.album, t.genre).any { it.lowercase().contains(q) }
                }.map { it.toMediaItem() }
                return Futures.immediateFuture(LibraryResult.ofItemList(results, params))
            }

            override fun onSetMediaItems(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                mediaItems: List<MediaItem>,
                startIndex: Int,
                startPosition: Long,
            ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> =
                super.onSetMediaItems(
                    session,
                    controller,
                    mediaItems.map { resolveMediaItem(it) },
                    startIndex,
                    startPosition,
                )

            override fun onAddMediaItems(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                mediaItems: List<MediaItem>,
            ): ListenableFuture<List<MediaItem>> =
                super.onAddMediaItems(session, controller, mediaItems.map { resolveMediaItem(it) })

            override fun onCustomCommand(
                session: MediaSession,
                controller: MediaSession.ControllerInfo,
                customCommand: SessionCommand,
                args: Bundle,
            ): ListenableFuture<SessionResult> {
                var effectsChanged = false
                when (customCommand.customAction) {
                    EQ_PRESET_COMMAND -> {
                        applyEqPreset(args.getString("preset") ?: "Flat")
                        effectsChanged = true
                    }
                    EQ_BAND_COMMAND -> {
                        setEqBand(args.intArg("band", 0), args.intArg("level_mb", 0))
                        effectsChanged = true
                    }
                    BASS_BOOST_COMMAND -> {
                        setBassBoost(args.intArg("strength", 0))
                        effectsChanged = true
                    }
                    PREAMP_CMD, PREAMP_COMMAND -> {
                        if (args.containsKey("preamp_db")) {
                            setPreampDb(args.floatArg("preamp_db", audioEffects.preampDb))
                        }
                        if (args.containsKey("loudness_gain_mb")) {
                            setLoudnessGain(args.intArg("loudness_gain_mb", audioEffects.loudnessGainMb))
                        }
                        effectsChanged = true
                    }
                    REVERB_CMD, REVERB_COMMAND -> {
                        when {
                            args.containsKey("preset") -> setReverbPreset(args.getString("preset") ?: "None")
                            args.containsKey("reverb_preset") ->
                                setReverbPreset(args.getString("reverb_preset") ?: "None")
                            args.containsKey("preset_id") ->
                                setReverbPreset(args.intArg("preset_id", 0))
                        }
                        effectsChanged = true
                    }
                    COMPRESSOR_CMD, COMPRESSOR_COMMAND -> {
                        if (args.containsKey("enabled")) {
                            setCompressorEnabled(args.boolArg("enabled", true))
                        }
                        if (args.containsKey("threshold_db")) {
                            setCompressorThresholdDb(
                                args.floatArg("threshold_db", audioEffects.compressorThresholdDb),
                            )
                        }
                        if (args.containsKey("ratio")) {
                            setCompressorRatio(args.floatArg("ratio", audioEffects.compressorRatio))
                        }
                        effectsChanged = true
                    }
                    NORMALIZE_CMD, NORMALIZE_COMMAND -> {
                        if (args.containsKey("gain_mb")) {
                            setLoudnessGain(args.intArg("gain_mb", audioEffects.loudnessGainMb))
                        }
                        when {
                            args.containsKey("enabled") -> setNormalization(args.boolArg("enabled", true))
                            args.containsKey("normalize") ->
                                setNormalization(args.boolArg("normalize", true))
                        }
                        effectsChanged = true
                    }
                    BALANCE_CMD, BALANCE_COMMAND -> {
                        setBalance(args.floatArg("balance", 0f))
                        effectsChanged = true
                    }
                    CROSSFADE_CMD, CROSSFADE_COMMAND -> {
                        val seconds = when {
                            args.containsKey("seconds") -> args.intArg("seconds", 0)
                            args.containsKey("crossfade_secs") -> args.intArg("crossfade_secs", 0)
                            else -> 0
                        }
                        setCrossfadeSecs(seconds)
                        effectsChanged = true
                    }
                    SLEEP_TIMER_CMD, SLEEP_TIMER_COMMAND -> {
                        val minutes = when {
                            args.containsKey("minutes") -> args.intArg("minutes", 0)
                            args.containsKey("enabled") && !args.boolArg("enabled", true) -> 0
                            else -> 0
                        }
                        setSleepTimerMinutes(minutes)
                    }
                }
                if (effectsChanged) persistEffectPrefs()
                return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
            }
        }
        val intent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pi = PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        session = MediaLibrarySession.Builder(this, player, callback)
            .setId("com.soundgiraffe.app")
            .setSessionActivity(pi)
            .build()
        syncAudioEffects()
        player.addListener(object : Player.Listener {
            override fun onTimelineChanged(timeline: Timeline, reason: Int) {
                persistState()
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                persistState()
                scrobbledForCurrentTrack = false
                applyReplayGainForCurrentItem()
                announceNowPlaying(force = true)
            }

            override fun onPositionDiscontinuity(
                oldPosition: Player.PositionInfo,
                newPosition: Player.PositionInfo,
                reason: Int,
            ) {
                if (!player.playWhenReady || reason == Player.DISCONTINUITY_REASON_AUTO_TRANSITION) {
                    persistState()
                }
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) {
                persistState()
            }

            override fun onRepeatModeChanged(repeatMode: Int) {
                persistState()
            }

            override fun onVolumeChanged(volume: Float) {
                if (rampActive && abs(volume - lastRampVolume) < 1e-4f) return
                if (programmaticVolume >= 0f && abs(volume - programmaticVolume) < 1e-4f) {
                    programmaticVolume = -1f
                    return
                }
                programmaticVolume = -1f
                rampActive = false
                baseVolume = volume
                persistState()
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_IDLE || playbackState == Player.STATE_ENDED) {
                    persistState()
                }
                if (playbackState == Player.STATE_READY) {
                    syncAudioVisualizer()
                    syncAudioEffects()
                    applyReplayGainForCurrentItem()
                    if (player.playWhenReady) {
                        announceNowPlaying()
                    }
                    applyCrossfadeRamp()
                }
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (isPlaying) {
                    syncAudioVisualizer()
                    syncAudioEffects()
                    announceNowPlaying()
                    applyCrossfadeRamp()
                } else {
                    restoreBaseVolume()
                }
                val state = player.playbackState
                if (!isPlaying && (!player.playWhenReady ||
                        state == Player.STATE_IDLE || state == Player.STATE_ENDED)) {
                    persistState()
                }
            }
        })
        applyReplayGainForCurrentItem()
        persistenceJob = serviceScope.launch {
            while (isActive) {
                delay(PERSIST_INTERVAL_MS)
                if (player.isPlaying) persistState()
            }
        }
        scrobbleJob = serviceScope.launch {
            while (isActive) {
                delay(SCROBBLE_POLL_INTERVAL_MS)
                maybeScrobbleCurrentTrack()
            }
        }
        flushJob = serviceScope.launch(Dispatchers.IO) {
            flushPendingScrobbles()
        }
        crossfadeJob = serviceScope.launch {
            while (isActive) {
                delay(CROSSFADE_TICK_MS)
                applyCrossfadeRamp()
            }
        }
    }

    private data class TrackMetadata(
        val artist: String,
        val title: String,
        val album: String,
    )

    private fun currentTrackMetadata(): TrackMetadata? {
        if (!::player.isInitialized) return null
        val metadata = player.currentMediaItem?.mediaMetadata ?: return null
        val artist = metadata.artist?.toString()?.trim().orEmpty()
        val title = metadata.title?.toString()?.trim().orEmpty()
        if (artist.isEmpty() || title.isEmpty()) return null
        val album = metadata.albumTitle?.toString()?.trim().orEmpty()
        return TrackMetadata(artist, title, album)
    }

    private fun announceNowPlaying(force: Boolean = false) {
        val track = currentTrackMetadata() ?: return
        val config = LastFmStore.load(this)
        if (!config.enabled || config.apiKey.isEmpty() || config.sessionKey.isEmpty()) return
        val key = "${player.currentMediaItemIndex}:${player.currentMediaItem?.mediaId}:" +
            "${track.artist}:${track.title}"
        if (!force && key == lastNowPlayingKey) return
        lastNowPlayingKey = key
        val durationMs = player.duration
        val durationSec = if (durationMs == C.TIME_UNSET || durationMs <= 0L) {
            0L
        } else {
            durationMs / 1000L
        }
        serviceScope.launch(Dispatchers.IO) {
            try {
                LastFmClient.updateNowPlaying(
                    track.artist,
                    track.title,
                    track.album,
                    durationSec,
                    config,
                )
            } catch (_: Exception) {
                // Last.fm updates are best-effort and failures must not log credentials.
            }
        }
    }

    private fun maybeScrobbleCurrentTrack() {
        if (!::player.isInitialized) return
        if (scrobbledForCurrentTrack || !player.isPlaying) return
        val track = currentTrackMetadata() ?: return
        val durationMs = player.duration
        if (durationMs == C.TIME_UNSET || durationMs <= 0L) return
        val positionMs = player.currentPosition
        if (positionMs < 0L) return
        val config = LastFmStore.load(this)
        if (!config.enabled || config.apiKey.isEmpty() || config.sessionKey.isEmpty()) return
        if (!LastFmClient.shouldScrobble(positionMs, durationMs)) return
        scrobbledForCurrentTrack = true
        val durationSec = durationMs / 1000L
        val timestampSec = System.currentTimeMillis() / 1000L
        serviceScope.launch(Dispatchers.IO) {
            try {
                LastFmClient.scrobble(
                    track.artist,
                    track.title,
                    track.album,
                    timestampSec,
                    durationSec,
                    config,
                )
            } catch (_: Exception) {
                try {
                    LastFmStore.queueScrobble(
                        this@PlaybackService,
                        ScrobbleEntry(
                            artist = track.artist,
                            title = track.title,
                            album = track.album,
                            timestampSec = timestampSec,
                            durationSec = durationSec,
                        ),
                    )
                } catch (_: Exception) {
                }
            }
        }
    }

    private fun flushPendingScrobbles() {
        try {
            val config = LastFmStore.load(this)
            if (config.enabled && config.apiKey.isNotEmpty() && config.sessionKey.isNotEmpty()) {
                LastFmStore.flushPending(this, config)
            }
        } catch (_: Exception) {
        }
    }

    private fun persistState() {
        if (!::player.isInitialized) return
        val count = player.mediaItemCount
        if (count == 0) {
            prefs.edit().remove(KEY_QUEUE_STATE).commit()
            return
        }
        val ids = JSONArray()
        for (i in 0 until count) {
            ids.put(player.getMediaItemAt(i).mediaId)
        }
        val state = JSONObject()
            .put("media_ids", ids)
            .put("current_index", player.currentMediaItemIndex.coerceIn(0, count - 1))
            .put("position_ms", player.currentPosition.coerceAtLeast(0L))
            .put("shuffle", player.shuffleModeEnabled)
            .put("repeat_mode", player.repeatMode)
            .put("volume", baseVolume.toDouble())
            .put("saved_at_ms", System.currentTimeMillis())
        prefs.edit().putString(KEY_QUEUE_STATE, state.toString()).commit()
    }

    private fun restoreSavedQueue() {
        val raw = prefs.getString(KEY_QUEUE_STATE, null) ?: return
        try {
            val state = JSONObject(raw)
            val idsArray = state.optJSONArray("media_ids")
            if (idsArray == null || idsArray.length() == 0) {
                prefs.edit().remove(KEY_QUEUE_STATE).commit()
                return
            }
            val savedIds = (0 until idsArray.length()).map { idsArray.optString(it) }
            val tracks = repo.loadLocalTracks().associateBy { it.id }
            val stations = repo.radioStations().associateBy { it.id }
            val resolved = savedIds.mapIndexedNotNull { index, id ->
                val item = tracks[id]?.toMediaItem() ?: stations[id]?.toMediaItem()
                if (item != null) index to item else null
            }
            if (resolved.isEmpty()) {
                prefs.edit().remove(KEY_QUEUE_STATE).commit()
                return
            }
            val savedIndex = state.optInt("current_index", 0).coerceIn(0, savedIds.lastIndex)
            val startIndex = resolved.indexOfFirst { it.first == savedIndex }
                .takeIf { it >= 0 }
                ?: savedIndex.coerceIn(0, resolved.lastIndex)
            val positionMs = state.optLong("position_ms", 0L).coerceAtLeast(0L)
            val volume = state.optDouble("volume", 1.0).toFloat()
                .takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 1f
            player.setMediaItems(resolved.map { it.second }, startIndex, positionMs)
            player.shuffleModeEnabled = state.optBoolean("shuffle", false)
            player.repeatMode = state.optInt("repeat_mode", Player.REPEAT_MODE_OFF).coerceIn(0, 2)
            baseVolume = volume
            player.volume = volume
            player.prepare()
        } catch (_: Exception) {
            prefs.edit().remove(KEY_QUEUE_STATE).commit()
        }
    }

    private fun resolveMediaItem(item: MediaItem): MediaItem {
        val query = item.requestMetadata.searchQuery
        if (!query.isNullOrBlank()) {
            val q = query.trim().lowercase()
            val match = repo.loadLocalTracks().firstOrNull { t ->
                listOf(t.title, t.artist, t.album, t.genre).any { it.lowercase().contains(q) }
            }
            if (match != null) return match.toMediaItem()
        }
        val id = item.mediaId
        if (id.isNotBlank()) {
            repo.loadLocalTracks().firstOrNull { it.id == id }?.toMediaItem()?.let { return it }
            repo.radioStations().firstOrNull { it.id == id }?.toMediaItem()?.let { return it }
        }
        return item
    }

    private fun loadAudioEffectPrefs() {
        try {
            AudioEffects.readPreferences(prefs, audioEffects)
        } catch (_: Exception) {
        }
        if (::player.isInitialized) {
            val savedVolume = prefs.getFloat(AudioEffects.PREF_MASTER_VOLUME, 1f)
                .takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 1f
            baseVolume = savedVolume
            player.volume = savedVolume
        }
    }

    private fun persistEffectPrefs() {
        try {
            AudioEffects.writePreferences(prefs, audioEffects)
        } catch (_: Exception) {
        }
    }

    private fun syncAudioEffects() {
        if (!::player.isInitialized) return
        val audioSession = player.audioSessionId
        if (audioSession <= 0) return
        if (audioEffects.isAttached && audioSession == effectsSessionId) return
        effectsSessionId = audioSession
        audioEffects.attach(audioSession)
    }

    private fun syncAudioVisualizer() {
        if (!::player.isInitialized) return
        val audioSession = player.audioSessionId
        if (audioSession <= 0) return
        if (AudioVisualizer.active && audioSession == visualizerSessionId) return
        visualizerSessionId = audioSession
        AudioVisualizer.attach(audioSession)
    }

    fun setEqBand(band: Int, levelMb: Int) {
        audioEffects.setEqBand(band, levelMb)
    }

    fun applyEqPreset(name: String) {
        audioEffects.applyEqPreset(name)
    }

    fun setBassBoost(strength: Int) {
        audioEffects.setBassBoost(strength)
    }

    fun setPreampDb(db: Float) {
        audioEffects.setPreampDb(db)
    }

    fun setLoudnessGain(gainMb: Int) {
        audioEffects.setLoudnessGain(gainMb)
    }

    fun setReverbPreset(name: String) {
        audioEffects.setReverbPreset(name)
    }

    fun setReverbPreset(preset: Int) {
        audioEffects.setReverbPreset(preset)
    }

    fun setCompressorEnabled(enabled: Boolean) {
        audioEffects.setCompressorEnabled(enabled)
    }

    fun setCompressorThresholdDb(db: Float) {
        audioEffects.setCompressorThresholdDb(db)
    }

    fun setCompressorRatio(ratio: Float) {
        audioEffects.setCompressorRatio(ratio)
    }

    fun setNormalization(enabled: Boolean) {
        audioEffects.setNormalization(enabled)
    }

    fun setBalance(balance: Float) {
        audioEffects.setBalance(balance)
    }

    fun setCrossfadeSecs(seconds: Int) {
        audioEffects.setCrossfadeSecs(seconds)
        if (audioEffects.crossfadeSecs <= 0) {
            restoreBaseVolume()
        } else {
            applyCrossfadeRamp()
        }
    }

    fun setSleepTimerMinutes(minutes: Int) {
        sleepTimerJob?.cancel()
        sleepTimerJob = null
        if (minutes <= 0) return
        val clamped = minutes.coerceIn(1, MAX_SLEEP_TIMER_MINUTES)
        sleepTimerJob = serviceScope.launch {
            delay(clamped * 60_000L)
            if (!::player.isInitialized) return@launch
            player.pause()
            player.playWhenReady = false
            persistState()
        }
    }

    private fun applyCrossfadeRamp() {
        if (!::player.isInitialized) return
        val fadeSeconds = audioEffects.crossfadeSecs
        if (fadeSeconds <= 0 || !player.isPlaying) {
            restoreBaseVolume()
            return
        }
        val duration = player.duration
        if (duration == C.TIME_UNSET || duration <= 0L) {
            restoreBaseVolume()
            return
        }
        val fadeMs = fadeSeconds * 1000L
        val position = player.currentPosition.coerceIn(0L, duration)
        val fadeIn = if (position < fadeMs) position.toFloat() / fadeMs.toFloat() else 1f
        val remaining = duration - position
        val fadeOut = if (remaining < fadeMs) remaining.toFloat() / fadeMs.toFloat() else 1f
        val factor = minOf(fadeIn, fadeOut).coerceIn(0f, 1f)
        setRampVolume(baseVolume * replayGainLinear * factor)
    }

    private fun setRampVolume(target: Float) {
        val clamped = target.coerceIn(0f, 1f)
        lastRampVolume = clamped
        rampActive = true
        programmaticVolume = clamped
        if (abs(player.volume - clamped) >= 1e-4f) {
            player.volume = clamped
        }
    }

    private fun restoreBaseVolume() {
        if (!::player.isInitialized) return
        val target = (baseVolume * replayGainLinear).coerceIn(0f, 1f)
        if (!rampActive && abs(player.volume - target) < 1e-4f) return
        rampActive = false
        lastRampVolume = target
        programmaticVolume = target
        player.volume = target
    }

    private fun applyReplayGainForCurrentItem() {
        if (!::player.isInitialized) return
        val item = player.currentMediaItem
        if (item == null) {
            clearReplayGainLookup()
            replayGainKey = null
            setReplayGainGain(1f)
            return
        }
        val path = localPathForMediaItem(item)
        if (path.isNullOrBlank()) {
            clearReplayGainLookup()
            replayGainKey = null
            setReplayGainGain(1f)
            return
        }
        val key = "${item.mediaId}|$path"
        if (key == replayGainKey || key == replayGainLoadingKey) return
        replayGainLoadingKey = key
        replayGainLookupJob?.cancel()
        replayGainLookupJob = serviceScope.launch {
            val tags = withContext(Dispatchers.IO) {
                try {
                    ReplayGain.readTagsFromFile(path)
                } catch (_: Exception) {
                    null
                }
            }
            if (!::player.isInitialized) return@launch
            val currentItem = player.currentMediaItem
            if (currentItem == null || currentItem.mediaId != item.mediaId) return@launch
            if (localPathForMediaItem(currentItem) != path) return@launch
            if (replayGainLoadingKey != key) return@launch
            replayGainLoadingKey = null
            replayGainKey = key
            val gainDb = tags?.trackGainDb ?: tags?.albumGainDb
            setReplayGainGain(if (gainDb != null) ReplayGain.gainLinear(gainDb) else 1f)
        }
    }

    private fun clearReplayGainLookup() {
        replayGainLookupJob?.cancel()
        replayGainLookupJob = null
        replayGainLoadingKey = null
    }

    private fun setReplayGainGain(gain: Float) {
        replayGainLinear = if (gain.isFinite() && gain > 0f) gain else 1f
        if (!::player.isInitialized) return
        if (player.isPlaying) applyCrossfadeRamp() else restoreBaseVolume()
    }

    private fun localPathForMediaItem(item: MediaItem): String? {
        val extraPath = item.mediaMetadata.extras?.getString(EXTRA_LOCAL_PATH)
        if (!extraPath.isNullOrBlank()) return extraPath
        val uri = item.localConfiguration?.uri ?: return null
        val scheme = uri.scheme
        if (scheme == null || scheme.equals("file", ignoreCase = true)) {
            return uri.path?.takeIf { it.isNotBlank() }
        }
        if (!scheme.equals("content", ignoreCase = true)) return null
        return try {
            repo.localPathForUri(uri.toString())
        } catch (_: Exception) {
            null
        }
    }

    fun isGaplessEnabled(): Boolean = gaplessEnabled

    fun setGaplessEnabled(enabled: Boolean) {
        gaplessEnabled = enabled
        prefs.edit().putBoolean(PREF_GAPLESS_ENABLED, enabled).apply()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaLibrarySession? = session

    override fun onDestroy() {
        sleepTimerJob?.cancel()
        crossfadeJob?.cancel()
        scrobbleJob?.cancel()
        flushJob?.cancel()
        persistenceJob?.cancel()
        replayGainLookupJob?.cancel()
        replayGainLookupJob = null
        serviceScope.cancel()
        persistState()
        AudioVisualizer.detach()
        visualizerSessionId = 0
        audioEffects.release()
        effectsSessionId = 0
        session?.release()
        player.release()
        session = null
        super.onDestroy()
    }
}

private fun Bundle.intArg(key: String, default: Int): Int = when (val value = get(key)) {
    is Number -> value.toInt()
    is String -> value.toIntOrNull() ?: default
    else -> default
}

private fun Bundle.floatArg(key: String, default: Float): Float = when (val value = get(key)) {
    is Number -> value.toFloat()
    is String -> value.toFloatOrNull() ?: default
    else -> default
}

private fun Bundle.boolArg(key: String, default: Boolean): Boolean = when (val value = get(key)) {
    is Boolean -> value
    is Number -> value.toInt() != 0
    is String -> value.equals("true", ignoreCase = true) || value == "1"
    else -> default
}

private fun browsable(id: String, title: String): MediaItem =
    MediaItem.Builder()
        .setMediaId(id)
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(title)
                .setIsBrowsable(true)
                .setIsPlayable(false)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                .build(),
        )
        .build()

private const val EXTRA_LOCAL_PATH = "com.soundgiraffe.app.LOCAL_PATH"

private fun Track.toMediaItem(): MediaItem =
    MediaItem.Builder()
        .setMediaId(id)
        .setUri(android.net.Uri.parse(uri))
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(title)
                .setArtist(artist)
                .setAlbumTitle(album)
                .setGenre(genre)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                .setExtras(Bundle().apply { putString(EXTRA_LOCAL_PATH, path) })
                .setIsBrowsable(false)
                .setIsPlayable(true)
                .build(),
        )
        .build()

private fun RadioStation.toMediaItem(): MediaItem =
    MediaItem.Builder()
        .setMediaId(id)
        .setUri(url)
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(name)
                .setArtist(genre.ifBlank { "Web Radio" })
                .setAlbumTitle(country)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                .setIsBrowsable(false)
                .setIsPlayable(true)
                .build(),
        )
        .build()
