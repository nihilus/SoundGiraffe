package com.soundgiraffe.app.data

import android.content.ContentValues
import android.content.Context
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.util.UUID

/** A track entry in a USB bundle manifest, matching the desktop `Track` fields. */
data class UsbTrack(
    val id: String,
    val path: String,
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val genre: String = "",
    val year: Int = 0,
    val durationMs: Long = 0L,
    val rating: Int = 0,
    val playCount: Int = 0,
)

/** A version 1 `.sgpl` playlist embedded in a USB bundle manifest. */
data class UsbPlaylist(
    val id: String,
    val name: String,
    val modifiedMs: Long,
    val json: JSONObject,
)

/** Version 1 USB/MTP bundle manifest compatible with `src/usb_sync.rs`. */
data class UsbManifest(
    val version: Int = UsbSyncManager.VERSION,
    val deviceId: String = "",
    val createdMs: Long = 0L,
    val revisions: Map<String, Long> = emptyMap(),
    val tracks: List<UsbTrack> = emptyList(),
    val playlists: List<UsbPlaylist> = emptyList(),
    val stations: List<RadioStation> = emptyList(),
    val files: Map<String, String> = emptyMap(),
)

/** Counts and per-item errors of a USB bundle export or import. */
data class BundleResult(
    val tracks: Int = 0,
    val playlists: Int = 0,
    val stations: Int = 0,
    val filesCopied: Int = 0,
    val conflicts: Int = 0,
    val errors: List<String> = emptyList(),
)

/**
 * Exports and imports a plain-folder USB/MTP bundle compatible with the desktop
 * `src/usb_sync.rs` implementation:
 *
 * - `<root>/SoundGiraffe/soundgiraffe-sync.json` (version 1 manifest)
 * - `<root>/SoundGiraffe/audio/<safe-filename>` (audio payloads keyed by track id)
 * - `<root>/SoundGiraffe/playlists/<safe-id>.sgpl` (version 1 `.sgpl` playlists)
 *
 * Metadata and playlist merges use last-write-wins millisecond revisions stored
 * in the app's SharedPreferences under `usb_sync_revisions`.
 */
object UsbSyncManager {
    const val BUNDLE_DIR = "SoundGiraffe"
    const val MANIFEST = "soundgiraffe-sync.json"
    const val VERSION = 1

    private const val AUDIO_DIR = "audio"
    private const val PLAYLISTS_DIR = "playlists"
    private const val PREFS_NAME = "soundgiraffe"
    private const val KEY_DEVICE_ID = "sync_device_id"
    private const val KEY_REVISIONS = "usb_sync_revisions"
    private const val KEY_RADIO_FAVORITES = "radio_favorites"

    private const val MAX_AUDIO_BYTES = 256L * 1024 * 1024
    private const val MAX_MANIFEST_BYTES = 16L * 1024 * 1024
    private const val MAX_PLAYLIST_BYTES = 4L * 1024 * 1024
    private const val MAX_REVISIONS_BYTES = 1024L * 1024
    private const val COPY_BUFFER_BYTES = 64 * 1024
    private const val MAX_NAME_LEN = 128

    /** Sanitizes an untrusted id into a safe single filename segment. */
    fun safeFileName(id: String): String {
        val cleaned = buildString(MAX_NAME_LEN) {
            for (c in id.trim().take(MAX_NAME_LEN)) {
                append(if (isSegmentChar(c)) c else '_')
            }
        }
        return cleaned.trim('_').ifEmpty { "item" }
    }

    /** True for a safe id or `.sgpl` filename stem (desktop `is_safe_segment`). */
    fun isSafeSegment(id: String): Boolean =
        id.isNotEmpty() && id.length <= MAX_NAME_LEN && !id.startsWith('.') &&
            id.all { isSegmentChar(it) }

    /** True for a safe relative audio filename inside `audio/` (desktop `safe_rel_filename`). */
    fun isSafeAudioFileName(name: String): Boolean =
        name.isNotEmpty() && name.length <= MAX_NAME_LEN && !name.startsWith('.') &&
            !name.contains("..") && !name.contains('/') && !name.contains('\\') &&
            !name.contains('\u0000') && name.all { isSegmentChar(it) || it == '.' }

    /** Validates a `files` map key before it is used as a lookup or revision key. */
    fun isSafeTrackKey(id: String): Boolean =
        id.isNotEmpty() && id.length <= MAX_NAME_LEN && !id.contains("..") &&
            !id.contains('/') && !id.contains('\\') && !id.contains('\u0000')

    /** Parses and validates a version 1 USB bundle manifest. */
    fun parseManifest(text: String): UsbManifest {
        val root = JSONObject(text)
        val version = root.optInt("version", -1)
        if (version != VERSION) {
            throw IllegalArgumentException("unsupported bundle version $version; expected $VERSION")
        }
        val files = LinkedHashMap<String, String>()
        root.optJSONObject("files")?.let { obj ->
            obj.keys().forEach { key ->
                if (!isSafeTrackKey(key)) {
                    throw IllegalArgumentException("unsafe track id in manifest: $key")
                }
                val name = obj.optString(key)
                if (!isSafeAudioFileName(name)) {
                    throw IllegalArgumentException("unsafe audio path for track $key: $name")
                }
                files[key] = name
            }
        }
        val playlists = ArrayList<UsbPlaylist>()
        root.optJSONArray("playlists").orEmpty().forEach { obj ->
            val id = obj.optString("id")
            if (!isSafeSegment(id)) {
                throw IllegalArgumentException("unsafe playlist id in manifest: $id")
            }
            val plVersion = obj.optInt("version", -1)
            if (plVersion != SgplCodec.VERSION) {
                throw IllegalArgumentException("unsupported .sgpl version $plVersion in $id")
            }
            playlists += UsbPlaylist(
                id = id,
                name = obj.optString("name"),
                modifiedMs = obj.optLong("modified_ms"),
                json = obj,
            )
        }
        return UsbManifest(
            version = version,
            deviceId = root.optString("device_id"),
            createdMs = root.optLong("created_ms"),
            revisions = longMap(root.optJSONObject("revisions")),
            tracks = root.optJSONArray("tracks").orEmpty().map(::parseTrack),
            playlists = playlists,
            stations = root.optJSONArray("stations").orEmpty().map(::parseStation),
            files = files,
        )
    }

    /** Serializes a manifest into the desktop-compatible UTF-8 JSON format. */
    fun serializeManifest(manifest: UsbManifest): String {
        val root = JSONObject()
            .put("version", VERSION)
            .put("device_id", manifest.deviceId)
            .put("created_ms", manifest.createdMs)
        val revisions = JSONObject()
        manifest.revisions.toSortedMap().forEach { (key, value) -> revisions.put(key, value) }
        root.put("revisions", revisions)
        val tracks = JSONArray()
        manifest.tracks.forEach { tracks.put(trackJson(it)) }
        root.put("tracks", tracks)
        val playlists = JSONArray()
        manifest.playlists.forEach { playlists.put(it.json) }
        root.put("playlists", playlists)
        val stations = JSONArray()
        manifest.stations.forEach { stations.put(stationJson(it)) }
        root.put("stations", stations)
        val files = JSONObject()
        manifest.files.toSortedMap().forEach { (key, value) -> files.put(key, value) }
        root.put("files", files)
        return root.toString(2)
    }

    /** Exports local tracks, playlists and radio stations into `<root>/SoundGiraffe`. */
    fun exportBundle(
        context: Context,
        root: File,
        repository: LibraryRepository,
    ): BundleResult {
        val errors = mutableListOf<String>()
        val bundleDir = File(root, BUNDLE_DIR)
        val audioDir = File(bundleDir, AUDIO_DIR)
        val playlistDir = File(bundleDir, PLAYLISTS_DIR)
        if (!mkdirs(audioDir) || !mkdirs(playlistDir)) {
            return BundleResult(errors = listOf("cannot create bundle directory: $bundleDir"))
        }
        val musicDir = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
        val deviceId = deviceId(context)
        val now = System.currentTimeMillis()
        val prefs = prefs(context)
        val localTracks = repository.loadLocalTracks()
        val tracksById = localTracks.associateBy { it.id }
        val files = LinkedHashMap<String, String>()
        val revisions = LinkedHashMap<String, Long>()
        val tracks = mutableListOf<UsbTrack>()
        val usedAudioNames = HashSet<String>()
        var filesCopied = 0

        for (track in localTracks) {
            val source = findAudioFile(track, musicDir)
            if (source == null) {
                errors += "track ${track.id}: audio file unavailable or exceeds 256 MiB"
                continue
            }
            val name = uniqueAudioName(track.id, source.name, usedAudioNames)
            val dest = File(audioDir, name)
            try {
                copyBounded(source, dest)
                filesCopied++
            } catch (e: IOException) {
                errors += "track ${track.id}: ${e.message ?: "copy failed"}"
                continue
            }
            files[track.id] = name
            revisions["track:${track.id}"] = now
            tracks += UsbTrack(
                id = track.id,
                path = source.absolutePath,
                title = track.title,
                artist = track.artist,
                album = track.album,
                genre = track.genre,
                year = track.year,
                durationMs = track.durationMs,
                rating = track.rating,
                playCount = track.playCount,
            )
        }

        val usedPlaylistNames = HashSet<String>()
        val playlistObjects = mutableListOf<UsbPlaylist>()
        for (playlist in repository.playlists()) {
            val id = safeFileName(playlist.id)
            val base = id.take(MAX_NAME_LEN - 10)
            var name = base
            var counter = 1
            while (!usedPlaylistNames.add(name)) {
                name = "$base-$counter"
                counter++
            }
            val entries = JSONArray()
            playlist.trackIds.forEach { trackId ->
                val t = tracksById[trackId]
                entries.put(
                    JSONObject()
                        .put("track_id", trackId)
                        .put("path", t?.path.orEmpty())
                        .put("title", t?.title.orEmpty())
                        .put("artist", t?.artist.orEmpty())
                        .put("duration_ms", t?.durationMs ?: 0L)
                        .put("rating", t?.rating ?: 0),
                )
            }
            val sgpl = SgplPlaylist(
                format = SgplCodec.FORMAT,
                version = SgplCodec.VERSION,
                name = playlist.name,
                description = "",
                mixing = SgplMixing(),
                rules = null,
                entries = playlist.trackIds.map { trackId ->
                    val t = tracksById[trackId]
                    SgplEntry(
                        trackId = trackId,
                        path = t?.path.orEmpty(),
                        title = t?.title.orEmpty(),
                        artist = t?.artist.orEmpty(),
                        durationMs = t?.durationMs ?: 0L,
                        rating = t?.rating ?: 0,
                    )
                },
                includes = emptyList(),
                tags = emptyList(),
            )
            val obj = JSONObject(SgplCodec.toJson(sgpl))
                .put("format", "sgpl")
                .put("version", SgplCodec.VERSION)
                .put("id", name)
                .put("name", playlist.name)
                .put("created_ms", now)
                .put("modified_ms", now)
                .put("metadata", JSONObject().put("source", "usb").put("device_id", deviceId))
                .put("entries", entries)
            val path = File(playlistDir, "$name.sgpl")
            try {
                writeBoundedText(path, obj.toString(2), MAX_PLAYLIST_BYTES)
            } catch (e: IOException) {
                errors += "playlist ${playlist.name}: ${e.message ?: "write failed"}"
                continue
            }
            revisions["playlist:$name"] = now
            playlistObjects += UsbPlaylist(name, playlist.name, now, obj)
        }

        val stations = repository.radioStations()
        stations.forEach { station ->
            revisions["station:${station.id}"] = now
        }
        repository.radioFavorites().forEach { id ->
            revisions["favorite:$id"] = now
        }
        revisions["library"] = now
        revisions["radio"] = now

        val manifest = UsbManifest(
            version = VERSION,
            deviceId = deviceId,
            createdMs = now,
            revisions = revisions,
            tracks = tracks,
            playlists = playlistObjects,
            stations = stations,
            files = files,
        )
        try {
            writeBoundedText(File(bundleDir, MANIFEST), serializeManifest(manifest), MAX_MANIFEST_BYTES)
        } catch (e: IOException) {
            errors += "manifest: ${e.message ?: "write failed"}"
        }
        return BundleResult(
            tracks = tracks.size,
            playlists = playlistObjects.size,
            stations = stations.size,
            filesCopied = filesCopied,
            errors = errors,
        )
    }

    /** Imports a bundle into the app library with last-write-wins metadata merges. */
    fun importBundle(
        context: Context,
        root: File,
        repository: LibraryRepository,
    ): BundleResult {
        val bundleDir = File(root, BUNDLE_DIR)
        val manifestFile = File(bundleDir, MANIFEST)
        val manifest = try {
            parseManifest(readBoundedText(manifestFile, MAX_MANIFEST_BYTES))
        } catch (e: Exception) {
            return BundleResult(errors = listOf("${manifestFile.name}: ${e.message ?: "invalid manifest"}"))
        }
        val musicDir = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
            ?: return BundleResult(errors = listOf("music directory unavailable"))
        if (!musicDir.isDirectory && !mkdirs(musicDir)) {
            return BundleResult(errors = listOf("cannot create music directory"))
        }

        val errors = mutableListOf<String>()
        val prefs = prefs(context)
        val revisions = readRevisions(prefs)
        val tracksById = manifest.tracks.associateBy { it.id }
        var tracksImported = 0
        var filesCopied = 0
        var conflicts = 0
        var playlistsMerged = 0
        var stationsMerged = 0

        for ((trackId, relName) in manifest.files) {
            val meta = tracksById[trackId]
            if (meta == null) {
                errors += "no track metadata for $trackId ($relName)"
                continue
            }
            val src = File(File(bundleDir, AUDIO_DIR), relName)
            val srcSize = try {
                checkBundleAudio(src)
            } catch (e: IOException) {
                errors += "audio/$relName: ${e.message ?: "unreadable"}"
                continue
            }
            val key = "track:$trackId"
            val incoming = maxOf(1L, manifest.revisions[key] ?: manifest.createdMs)
            val stored = revisions[key] ?: 0L
            val dest = File(musicDir, "${safeFileName(trackId)}.${extensionOf(relName)}")
            val hasLocalState = revisions.containsKey(key) ||
                prefs.contains("rating:$trackId") || prefs.contains("plays:$trackId") || dest.isFile
            if (hasLocalState && stored >= incoming) {
                if (stored > incoming) conflicts++
                continue
            }
            if (!dest.isFile || !filesEqual(src, dest)) {
                try {
                    copyBounded(src, dest)
                    filesCopied++
                } catch (e: IOException) {
                    errors += "audio/$relName: ${e.message ?: "copy failed"}"
                    continue
                }
                scanAudio(context, dest, meta)
            }
            mergeTrackMetadata(prefs, meta)
            revisions[key] = incoming
            tracksImported++
        }

        val localPlaylists = repository.playlists().toMutableList()
        val playlistDir = File(bundleDir, PLAYLISTS_DIR)
        playlistDir.listFiles()?.sortedBy { it.name }?.forEach { file ->
            val stem = file.name.substringBeforeLast('.', "")
            if (!file.name.endsWith(".sgpl", ignoreCase = true) || !isSafeSegment(stem)) {
                if (file.name.endsWith(".sgpl", ignoreCase = true)) {
                    errors += "unsafe playlist filename: ${file.name}"
                }
                return@forEach
            }
            val parsed = try {
                checkBundleAudio(file)
                parsePlaylist(readBoundedText(file, MAX_PLAYLIST_BYTES))
            } catch (e: Exception) {
                errors += "${PLAYLISTS_DIR}/${file.name}: ${e.message ?: "invalid .sgpl"}"
                return@forEach
            }
            if (!isSafeSegment(parsed.id)) {
                errors += "unsafe playlist id in ${file.name}: ${parsed.id}"
                return@forEach
            }
            val key = "playlist:${parsed.id}"
            val incoming = maxOf(1L, manifest.revisions[key] ?: parsed.modifiedMs)
            val stored = revisions[key] ?: 0L
            if (stored >= incoming) {
                if (stored > incoming) conflicts++
                return@forEach
            }
            val sgpl = parsed.sgpl
            val auto = sgpl.rules != null
            val trackIds = if (auto) emptyList() else sgpl.entries.map { it.trackId }.filter { it.isNotBlank() }
            val merged = Playlist(id = parsed.id, name = sgpl.name.ifBlank { "Untitled" }, trackIds = trackIds, auto = auto)
            val index = localPlaylists.indexOfFirst { it.id == merged.id || it.name == merged.name }
            if (index >= 0) {
                if (localPlaylists[index] != merged) {
                    localPlaylists[index] = merged
                    playlistsMerged++
                }
            } else {
                localPlaylists += merged
                playlistsMerged++
            }
            revisions[key] = incoming
        }
        if (playlistsMerged > 0) repository.savePlaylists(localPlaylists)

        val localStations = repository.radioStations().toMutableList()
        for (station in manifest.stations) {
            if (station.id.isBlank() || !station.url.startsWith("http")) {
                errors += "invalid station: ${station.name}"
                continue
            }
            val key = "station:${station.id}"
            val incoming = maxOf(1L, manifest.revisions[key] ?: manifest.createdMs)
            val stored = revisions[key] ?: 0L
            if (stored >= incoming) {
                if (stored > incoming) conflicts++
                continue
            }
            val index = localStations.indexOfFirst { it.id == station.id || it.url == station.url }
            if (index >= 0) {
                val existingId = localStations[index].id
                val merged = station.copy(id = existingId)
                if (localStations[index] != merged) {
                    localStations[index] = merged
                    stationsMerged++
                }
            } else {
                localStations += station
                stationsMerged++
            }
            revisions[key] = incoming
        }
        if (stationsMerged > 0) repository.saveRadioStations(localStations)

        val favorites = repository.radioFavorites().toMutableSet()
        var favoritesChanged = false
        val stationIds = localStations.map { it.id }.toSet()
        manifest.revisions.keys.forEach { key ->
            val id = key.removePrefix("favorite:")
            if (key.startsWith("favorite:") && id in stationIds && favorites.add(id)) {
                favoritesChanged = true
            }
        }
        if (favoritesChanged) {
            prefs.edit().putStringSet(KEY_RADIO_FAVORITES, favorites).apply()
        }
        saveRevisions(prefs, revisions)
        prefs.edit().commit()

        return BundleResult(
            tracks = tracksImported,
            playlists = playlistsMerged,
            stations = stationsMerged,
            filesCopied = filesCopied,
            conflicts = conflicts,
            errors = errors,
        )
    }

    private fun isSegmentChar(c: Char): Boolean =
        c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '-' || c == '_'

    private fun prefs(context: Context) =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private fun deviceId(context: Context): String {
        val prefs = prefs(context)
        val existing = prefs.getString(KEY_DEVICE_ID, null)?.takeIf { it.isNotBlank() }
        if (existing != null) return existing
        val generated = "android-${UUID.randomUUID()}"
        prefs.edit().putString(KEY_DEVICE_ID, generated).apply()
        return generated
    }

    private fun parseTrack(obj: JSONObject): UsbTrack = UsbTrack(
        id = obj.optString("id"),
        path = obj.optString("path"),
        title = obj.optString("title"),
        artist = obj.optString("artist"),
        album = obj.optString("album"),
        genre = obj.optString("genre"),
        year = obj.optInt("year"),
        durationMs = obj.optLong("duration_ms"),
        rating = obj.optInt("rating"),
        playCount = obj.optInt("play_count"),
    )

    private fun trackJson(track: UsbTrack): JSONObject = JSONObject()
        .put("id", track.id)
        .put("path", track.path)
        .put("title", track.title)
        .put("artist", track.artist)
        .put("album_artist", "")
        .put("album", track.album)
        .put("genre", track.genre)
        .put("year", track.year)
        .put("track", 0)
        .put("disc", 1)
        .put("duration_ms", track.durationMs)
        .put("size_bytes", 0)
        .put("rating", track.rating)
        .put("play_count", track.playCount)
        .put("last_played", 0)
        .put("lyrics", "")
        .put("comment", "")
        .put("cover_path", JSONObject.NULL)

    private fun parseStation(obj: JSONObject): RadioStation = RadioStation(
        id = obj.optString("id"),
        name = obj.optString("name"),
        url = obj.optString("url"),
        genre = obj.optString("genre"),
        country = obj.optString("country"),
        bitrate = obj.optInt("bitrate"),
    )

    private fun stationJson(station: RadioStation): JSONObject = JSONObject()
        .put("id", station.id)
        .put("name", station.name)
        .put("url", station.url)
        .put("genre", station.genre)
        .put("country", station.country)
        .put("bitrate", station.bitrate)
        .put("codec", "")
        .put("homepage", "")
        .put("favicon", "")

    private data class ParsedPlaylist(val id: String, val modifiedMs: Long, val sgpl: SgplPlaylist)

    private fun parsePlaylist(text: String): ParsedPlaylist {
        val obj = JSONObject(text)
        val version = obj.optInt("version", -1)
        if (version != SgplCodec.VERSION) {
            throw IllegalArgumentException("unsupported .sgpl version $version")
        }
        return ParsedPlaylist(
            id = obj.optString("id"),
            modifiedMs = obj.optLong("modified_ms"),
            sgpl = SgplCodec.fromJson(obj.toString()),
        )
    }

    private fun longMap(obj: JSONObject?): Map<String, Long> {
        if (obj == null) return emptyMap()
        return obj.keys().asSequence().associateWith { obj.optLong(it) }
    }

    private fun readRevisions(prefs: android.content.SharedPreferences): MutableMap<String, Long> {
        val text = prefs.getString(KEY_REVISIONS, null) ?: return mutableMapOf()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_REVISIONS_BYTES) return mutableMapOf()
        return runCatching { longMap(JSONObject(text)).toMutableMap() }.getOrDefault(mutableMapOf())
    }

    private fun saveRevisions(prefs: android.content.SharedPreferences, revisions: Map<String, Long>) {
        val obj = JSONObject()
        revisions.toSortedMap().forEach { (key, value) -> obj.put(key, value) }
        val text = obj.toString()
        if (text.toByteArray(StandardCharsets.UTF_8).size <= MAX_REVISIONS_BYTES) {
            prefs.edit().putString(KEY_REVISIONS, text).apply()
        }
    }

    private fun mergeTrackMetadata(prefs: android.content.SharedPreferences, track: UsbTrack) {
        if (track.rating > 0 && prefs.getInt("rating:${track.id}", 0) == 0) {
            prefs.edit().putInt("rating:${track.id}", track.rating.coerceIn(0, 5)).apply()
        }
        val local = prefs.getInt("plays:${track.id}", 0)
        if (track.playCount > local) {
            prefs.edit().putInt("plays:${track.id}", track.playCount).apply()
        }
    }

    private fun findAudioFile(track: Track, musicDir: File?): File? {
        val candidates = listOfNotNull(
            track.path.takeIf { it.isNotBlank() }?.let(::File),
            musicDir?.let { File(it, "${safeFileName(track.id)}.${extensionOf(track.path)}") },
        )
        return candidates.firstOrNull { isRegularFile(it) && it.length() <= MAX_AUDIO_BYTES }
    }

    private fun uniqueAudioName(trackId: String, fileName: String, used: MutableSet<String>): String {
        val prefix = safeFileName(trackId).take(24)
        val stem = safeFileName(fileName.substringBeforeLast('.', fileName)).take(72)
        val ext = safeFileName(fileName.substringAfterLast('.', "bin")).take(8)
        val base = "$prefix-$stem.$ext"
        var name = base
        var counter = 1
        while (!used.add(name)) {
            name = "$prefix-$stem-$counter.$ext"
            counter++
        }
        return name
    }

    private fun extensionOf(path: String): String {
        val name = path.substringAfterLast('/').substringAfterLast('\\')
        val raw = name.substringAfterLast('.', "").lowercase()
        val ext = raw.takeWhile { it in 'a'..'z' || it in '0'..'9' }
        return ext.take(8).ifBlank { "mp3" }
    }

    private fun mkdirs(dir: File): Boolean = dir.isDirectory || dir.mkdirs()

    private fun isRegularFile(file: File): Boolean =
        !Files.isSymbolicLink(file.toPath()) && file.isFile

    private fun checkBundleAudio(file: File): Long {
        if (Files.isSymbolicLink(file.toPath()) || !file.isFile) {
            throw IOException("not a regular file")
        }
        val size = file.length()
        if (size > MAX_AUDIO_BYTES) throw IOException("exceeds 256 MiB limit")
        return size
    }

    private fun filesEqual(a: File, b: File): Boolean {
        if (!isRegularFile(a) || !isRegularFile(b) || a.length() != b.length()) return false
        FileInputStream(a).use { left ->
            FileInputStream(b).use { right ->
                val lb = ByteArray(COPY_BUFFER_BYTES)
                val rb = ByteArray(COPY_BUFFER_BYTES)
                while (true) {
                    val ln = left.read(lb)
                    val rn = right.read(rb)
                    if (ln != rn) return false
                    if (ln < 0) return true
                    if (!lb.copyOf(ln).contentEquals(rb.copyOf(rn))) return false
                }
            }
        }
    }

    private fun copyBounded(source: File, dest: File) {
        source.parentFile?.let { if (!mkdirs(it)) throw IOException("cannot create ${it.path}") }
        val tmp = File(dest.parentFile, ".${dest.name}.tmp-${System.nanoTime()}")
        var total = 0L
        try {
            FileInputStream(source).use { input ->
                FileOutputStream(tmp).use { output ->
                    val buffer = ByteArray(COPY_BUFFER_BYTES)
                    while (true) {
                        val n = input.read(buffer)
                        if (n <= 0) break
                        total += n
                        if (total > MAX_AUDIO_BYTES) {
                            throw IOException("exceeds 256 MiB limit")
                        }
                        output.write(buffer, 0, n)
                    }
                    output.flush()
                }
            }
            if (dest.exists() && !dest.delete()) throw IOException("cannot replace ${dest.name}")
            if (!tmp.renameTo(dest)) throw IOException("cannot write ${dest.name}")
        } finally {
            if (tmp.exists()) tmp.delete()
        }
    }

    private fun readBoundedText(file: File, limit: Long): String {
        val size = file.length()
        if (size > limit) throw IOException("${file.name}: exceeds $limit byte limit")
        val bytes = FileInputStream(file).use { input ->
            val out = java.io.ByteArrayOutputStream()
            val buffer = ByteArray(COPY_BUFFER_BYTES)
            var total = 0L
            while (true) {
                val n = input.read(buffer)
                if (n <= 0) break
                total += n
                if (total > limit) throw IOException("${file.name}: exceeds $limit byte limit")
                out.write(buffer, 0, n)
            }
            out.toByteArray()
        }
        return String(bytes, StandardCharsets.UTF_8)
    }

    private fun writeBoundedText(file: File, text: String, limit: Long) {
        val bytes = text.toByteArray(StandardCharsets.UTF_8)
        if (bytes.size > limit) throw IOException("${file.name}: exceeds $limit byte limit")
        file.parentFile?.let { if (!mkdirs(it)) throw IOException("cannot create ${it.path}") }
        copyBoundedBytes(bytes, file)
    }

    private fun copyBoundedBytes(bytes: ByteArray, dest: File) {
        val tmp = File(dest.parentFile, ".${dest.name}.tmp-${System.nanoTime()}")
        try {
            FileOutputStream(tmp).use { it.write(bytes); it.flush() }
            if (dest.exists() && !dest.delete()) throw IOException("cannot replace ${dest.name}")
            if (!tmp.renameTo(dest)) throw IOException("cannot write ${dest.name}")
        } finally {
            if (tmp.exists()) tmp.delete()
        }
    }

    private fun scanAudio(context: Context, file: File, track: UsbTrack) {
        val path = file.absolutePath
        MediaScannerConnection.scanFile(context, arrayOf(path), null) { _, _ ->
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val values = ContentValues().apply {
                    put(MediaStore.Audio.Media.TITLE, track.title)
                    put(MediaStore.Audio.Media.ARTIST, track.artist)
                    put(MediaStore.Audio.Media.ALBUM, track.album)
                    put(MediaStore.Audio.Media.YEAR, track.year)
                    put(MediaStore.Audio.Media.DURATION, track.durationMs)
                }
                runCatching {
                    context.contentResolver.update(
                        MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
                        values,
                        "${MediaStore.Audio.Media.DATA}=?",
                        arrayOf(path),
                    )
                }
            }
        }
    }

    private fun JSONArray?.orEmpty(): List<JSONObject> =
        if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }
}
