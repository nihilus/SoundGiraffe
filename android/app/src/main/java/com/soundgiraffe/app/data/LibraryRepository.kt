package com.soundgiraffe.app.data

import android.content.ContentUris
import android.content.Context
import android.content.SharedPreferences
import android.database.Cursor
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.MediaStore
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

private const val HEX_DIGITS = "0123456789abcdef"
private const val COVER_USER_AGENT = "SoundGiraffe/0.1"
private const val MAX_REMOTE_JSON_BYTES = 512 * 1024
private const val MAX_REMOTE_IMAGE_BYTES = 4 * 1024 * 1024
private const val COVER_CONNECT_TIMEOUT_MS = 8_000
private const val COVER_READ_TIMEOUT_MS = 12_000
private const val LYRICS_CONNECT_TIMEOUT_MS = 8_000
private const val LYRICS_READ_TIMEOUT_MS = 15_000
private const val LYRICS_CACHE_TTL_MS = 30L * 24L * 60L * 60L * 1000L
private const val MAX_IMAGE_REDIRECTS = 3
private const val MAX_IMAGE_SOURCE_DIMENSION = 8192
private const val MAX_DECODED_IMAGE_DIMENSION = 1024
private val PNG_MAGIC = intArrayOf(0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
private val RELEASE_ID_REGEX = Regex(
    "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
)

fun normalizeArtworkUrl(url: String): String = normalizeArtworkUrlImpl(url)

fun artworkCacheKey(artist: String, album: String): String = artworkCacheKeyImpl(artist, album)

fun clearLyricsCache(context: Context) {
    context.getSharedPreferences("soundgiraffe", Context.MODE_PRIVATE)
        .edit()
        .remove("lyrics_cache")
        .apply()
}

private fun normalizeArtworkUrlImpl(url: String): String {
    val trimmed = url.trim()
    if (trimmed.isEmpty() || !isHttpUrl(trimmed)) return ""
    return trimmed.replace("100x100bb", "600x600bb")
}

private fun artworkCacheKeyImpl(artist: String, album: String): String =
    sha256Hex("${artist.trim().lowercase()}|${album.trim().lowercase()}")

private fun sha256Hex(text: String): String {
    val digest = MessageDigest.getInstance("SHA-256")
        .digest(text.toByteArray(Charsets.UTF_8))
    val out = StringBuilder(digest.size * 2)
    for (byte in digest) {
        val value = byte.toInt() and 0xff
        out.append(HEX_DIGITS[value ushr 4])
        out.append(HEX_DIGITS[value and 0x0f])
    }
    return out.toString()
}

private fun isHttpUrl(url: String): Boolean =
    url.startsWith("https://", ignoreCase = true) ||
        url.startsWith("http://", ignoreCase = true)

private fun hasSupportedImageMagic(bytes: ByteArray): Boolean {
    if (bytes.size >= 3 &&
        bytes[0] == 0xFF.toByte() &&
        bytes[1] == 0xD8.toByte() &&
        bytes[2] == 0xFF.toByte()
    ) {
        return true
    }
    if (bytes.size >= PNG_MAGIC.size) {
        for (i in PNG_MAGIC.indices) {
            if ((bytes[i].toInt() and 0xff) != PNG_MAGIC[i]) return false
        }
        return true
    }
    return false
}

/** MediaStore library + local preferences + desktop sync state. */
class LibraryRepository(private val context: Context) {
    private val prefs: SharedPreferences =
        context.getSharedPreferences("soundgiraffe", Context.MODE_PRIVATE)

    private val artworkCache = object : LinkedHashMap<String, ImageBitmap>(ARTWORK_CACHE_CAP, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ImageBitmap>?): Boolean =
            size > ARTWORK_CACHE_CAP
    }

    private val remoteArtworkCache = object : LinkedHashMap<String, Bitmap>(REMOTE_ARTWORK_CACHE_CAP, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Bitmap>?): Boolean =
            size > REMOTE_ARTWORK_CACHE_CAP
    }

    fun loadEmbeddedArtwork(context: Context, uri: Uri): ImageBitmap? {
        val key = uri.toString()
        synchronized(artworkCache) {
            artworkCache[key]?.let { return it }
        }
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            val bytes = retriever.embeddedPicture ?: return null
            if (bytes.isEmpty() || bytes.size > MAX_ARTWORK_BYTES) return null
            val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
            val image = bitmap.asImageBitmap()
            synchronized(artworkCache) { artworkCache[key] = image }
            image
        } catch (_: Exception) {
            null
        } finally {
            try {
                retriever.release()
            } catch (_: Exception) {
            }
        }
    }

    suspend fun fetchRemoteArtwork(
        context: Context,
        artist: String,
        title: String,
        album: String,
    ): Bitmap? = withContext(Dispatchers.IO) {
        try {
            fetchRemoteArtworkOnIo(context, artist, title, album)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            null
        }
    }

    private fun fetchRemoteArtworkOnIo(
        context: Context,
        artist: String,
        title: String,
        album: String,
    ): Bitmap? {
        val cleanArtist = artist.trim()
        val cleanTitle = title.trim()
        val cleanAlbum = album.trim()
        if (cleanArtist.isEmpty() || cleanAlbum.isEmpty()) return null
        val key = artworkCacheKeyImpl(cleanArtist, cleanAlbum)
        synchronized(remoteArtworkCache) {
            remoteArtworkCache[key]?.let { return it }
        }
        val dir = File(context.filesDir, COVER_CACHE_DIR)
        val cacheFile = File(dir, "$key.jpg")
        readCachedArtwork(dir, cacheFile)?.let { bitmap ->
            synchronized(remoteArtworkCache) { remoteArtworkCache[key] = bitmap }
            return bitmap
        }
        val downloaded = fetchItunesArtworkUrl(cleanArtist, cleanAlbum)
            ?.let { fetchValidatedArtwork(it) }
            ?: fetchMusicBrainzArtworkUrl(cleanArtist, cleanTitle, cleanAlbum)
                ?.let { fetchValidatedArtwork(it) }
            ?: return null
        val (imageBytes, bitmap) = downloaded
        writeCachedArtwork(dir, cacheFile, imageBytes)
        synchronized(remoteArtworkCache) { remoteArtworkCache[key] = bitmap }
        return bitmap
    }

    private fun fetchItunesArtworkUrl(artist: String, album: String): String? = try {
        val term = encode("$artist $album")
        val url = "https://itunes.apple.com/search?term=$term&entity=album&limit=1"
        val bytes = httpGetBounded(url, "application/json", MAX_REMOTE_JSON_BYTES)
        val results = bytes?.let { JSONObject(String(it, Charsets.UTF_8)).optJSONArray("results") }
        val artworkUrl = results?.optJSONObject(0)?.optString("artworkUrl100")?.trim().orEmpty()
        if (artworkUrl.isEmpty()) null else normalizeArtworkUrlImpl(artworkUrl).ifEmpty { null }
    } catch (_: Exception) {
        null
    }

    private fun fetchMusicBrainzArtworkUrl(artist: String, title: String, album: String): String? = try {
        val release = album.ifBlank { title }
        val query = if (artist.isBlank() || release.isBlank()) {
            null
        } else {
            encode("release:\"${escapeQuery(release)}\" AND artist:\"${escapeQuery(artist)}\"")
        }
        val url = query?.let { "https://musicbrainz.org/ws/2/release?query=$it&fmt=json&limit=1" }
        val bytes = url?.let { httpGetBounded(it, "application/json", MAX_REMOTE_JSON_BYTES) }
        val releases = bytes?.let { JSONObject(String(it, Charsets.UTF_8)).optJSONArray("releases") }
        val releaseId = releases?.optJSONObject(0)?.optString("id")?.trim().orEmpty()
        if (!RELEASE_ID_REGEX.matches(releaseId)) {
            null
        } else {
            "https://coverartarchive.org/release/$releaseId/front-500"
        }
    } catch (_: Exception) {
        null
    }

    private fun escapeQuery(value: String): String =
        value.replace("\\", "\\\\").replace("\"", "\\\"")

    private fun fetchValidatedArtwork(url: String): Pair<ByteArray, Bitmap>? {
        val normalized = normalizeArtworkUrlImpl(url)
        if (normalized.isEmpty()) return null
        val bytes = downloadImage(normalized) ?: return null
        val bitmap = decodeArtwork(bytes) ?: return null
        return bytes to bitmap
    }

    private fun httpGetBounded(
        url: String,
        accept: String?,
        maxBytes: Int,
        connectTimeoutMs: Int = COVER_CONNECT_TIMEOUT_MS,
        readTimeoutMs: Int = COVER_READ_TIMEOUT_MS,
    ): ByteArray? {
        val connection = try {
            URL(url).openConnection() as HttpURLConnection
        } catch (_: Exception) {
            return null
        }
        return try {
            connection.connectTimeout = connectTimeoutMs
            connection.readTimeout = readTimeoutMs
            connection.instanceFollowRedirects = true
            connection.setRequestProperty("User-Agent", COVER_USER_AGENT)
            if (accept != null) connection.setRequestProperty("Accept", accept)
            if (connection.responseCode !in 200..299) return null
            readBounded(connection.inputStream, maxBytes)
        } catch (_: Exception) {
            null
        } finally {
            connection.disconnect()
        }
    }

    private fun downloadImage(url: String): ByteArray? {
        var currentUrl = url
        for (hop in 0..MAX_IMAGE_REDIRECTS) {
            if (!isHttpUrl(currentUrl)) return null
            val connection = try {
                URL(currentUrl).openConnection() as HttpURLConnection
            } catch (_: Exception) {
                return null
            }
            try {
                connection.connectTimeout = COVER_CONNECT_TIMEOUT_MS
                connection.readTimeout = COVER_READ_TIMEOUT_MS
                connection.instanceFollowRedirects = false
                connection.setRequestProperty("User-Agent", COVER_USER_AGENT)
                connection.setRequestProperty("Accept", "image/*")
                val code = connection.responseCode
                if (code in 300..399) {
                    val location = connection.getHeaderField("Location") ?: return null
                    val next = try {
                        URL(URL(currentUrl), location).toString()
                    } catch (_: Exception) {
                        return null
                    }
                    if (!isHttpUrl(next)) return null
                    currentUrl = next
                    continue
                }
                if (code !in 200..299) return null
                if (connection.contentLengthLong > MAX_REMOTE_IMAGE_BYTES) return null
                return readBounded(connection.inputStream, MAX_REMOTE_IMAGE_BYTES)
            } catch (_: Exception) {
                return null
            } finally {
                connection.disconnect()
            }
        }
        return null
    }

    private fun decodeArtwork(bytes: ByteArray): Bitmap? {
        if (bytes.isEmpty() || bytes.size > MAX_REMOTE_IMAGE_BYTES) return null
        if (!hasSupportedImageMagic(bytes)) return null
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                null
            } else if (bounds.outWidth > MAX_IMAGE_SOURCE_DIMENSION ||
                bounds.outHeight > MAX_IMAGE_SOURCE_DIMENSION
            ) {
                null
            } else {
                var sample = 1
                while (bounds.outWidth / sample > MAX_DECODED_IMAGE_DIMENSION ||
                    bounds.outHeight / sample > MAX_DECODED_IMAGE_DIMENSION
                ) {
                    sample *= 2
                }
                val options = BitmapFactory.Options().apply { inSampleSize = sample }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            }
        } catch (_: Throwable) {
            null
        }
    }

    private fun readCachedArtwork(dir: File, file: File): Bitmap? {
        return try {
            if (!file.isFile || file.length() <= 0L || file.length() > MAX_REMOTE_IMAGE_BYTES) return null
            if (file.canonicalFile.parentFile != dir.canonicalFile) return null
            val bytes = file.inputStream().use { readBounded(it, MAX_REMOTE_IMAGE_BYTES) } ?: return null
            val bitmap = decodeArtwork(bytes)
            if (bitmap == null) file.delete()
            bitmap
        } catch (_: Exception) {
            null
        }
    }

    private fun writeCachedArtwork(dir: File, file: File, bytes: ByteArray) {
        try {
            if (!dir.exists() && !dir.mkdirs() && !dir.isDirectory) return
            if (file.canonicalFile.parentFile != dir.canonicalFile) return
            val temp = File.createTempFile("cover-", ".tmp", dir)
            try {
                FileOutputStream(temp).use { it.write(bytes) }
                if (file.exists()) file.delete()
                if (!temp.renameTo(file)) {
                    temp.delete()
                    return
                }
            } catch (_: Exception) {
                temp.delete()
                return
            }
            pruneCoverCache(dir)
        } catch (_: Exception) {
        }
    }

    private fun pruneCoverCache(dir: File) {
        try {
            val files = dir.listFiles { f -> f.isFile && f.name.endsWith(".jpg") } ?: return
            if (files.size <= MAX_COVER_CACHE_FILES) return
            files.sortedBy { it.lastModified() }
                .take(files.size - MAX_COVER_CACHE_FILES)
                .forEach { it.delete() }
        } catch (_: Exception) {
        }
    }

    suspend fun fetchLyrics(
        artist: String,
        title: String,
        album: String,
        durationSec: Int,
        path: String = "",
        force: Boolean = false,
    ): String? = withContext(Dispatchers.IO) {
        try {
            fetchLyricsOnIo(artist, title, album, durationSec, path, force)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Throwable) {
            null
        }
    }

    private fun fetchLyricsOnIo(
        artist: String,
        title: String,
        album: String,
        durationSec: Int,
        path: String,
        force: Boolean,
    ): String? {
        val cleanArtist = artist.trim()
        val cleanTitle = title.trim()
        val hasIdentity = cleanArtist.isNotEmpty() && cleanTitle.isNotEmpty()
        val cacheKey = if (hasIdentity) {
            "${cleanArtist.lowercase()}|${cleanTitle.lowercase()}"
        } else {
            null
        }
        if (!force && cacheKey != null) {
            cachedLyrics(cacheKey)?.let { return it }
        }
        if (path.isNotBlank()) {
            readSidecarLyrics(path)?.let { lyrics ->
                if (cacheKey != null) cacheLyrics(cacheKey, lyrics)
                return lyrics
            }
            readEmbeddedLyrics(path)?.let { lyrics ->
                if (cacheKey != null) cacheLyrics(cacheKey, lyrics)
                return lyrics
            }
        }
        if (!hasIdentity) return null

        val lyrics = fetchLyricsFromLrclib(cleanArtist, cleanTitle, album.trim(), durationSec)
            ?: fetchLyricsFromLyricsOvh(cleanArtist, cleanTitle)
            ?: return null
        cacheKey?.let { cacheLyrics(it, lyrics) }
        return lyrics
    }

    private fun fetchLyricsFromLrclib(
        artist: String,
        title: String,
        album: String,
        durationSec: Int,
    ): String? = try {
        val query = buildString {
            append("artist_name=").append(encode(artist))
            append("&track_name=").append(encode(title))
            if (album.isNotBlank()) append("&album_name=").append(encode(album))
            if (durationSec > 0) append("&duration=").append(durationSec)
        }
        val bytes = httpGetBounded(
            "https://lrclib.net/api/get?$query",
            "application/json",
            MAX_LYRICS_RESPONSE_BYTES,
            LYRICS_CONNECT_TIMEOUT_MS,
            LYRICS_READ_TIMEOUT_MS,
        ) ?: return null
        val json = JSONObject(String(bytes, Charsets.UTF_8))
        json.optString("syncedLyrics").takeIf { it.isNotBlank() }
            ?: json.optString("plainLyrics").takeIf { it.isNotBlank() }
    } catch (_: Exception) {
        null
    }

    private fun fetchLyricsFromLyricsOvh(artist: String, title: String): String? = try {
        val url = "https://api.lyrics.ovh/v1/${encodePathSegment(artist)}/${encodePathSegment(title)}"
        val bytes = httpGetBounded(
            url,
            "application/json",
            MAX_LYRICS_RESPONSE_BYTES,
            LYRICS_CONNECT_TIMEOUT_MS,
            LYRICS_READ_TIMEOUT_MS,
        ) ?: return null
        val json = JSONObject(String(bytes, Charsets.UTF_8))
        json.optString("lyrics").takeIf { it.isNotBlank() }
    } catch (_: Exception) {
        null
    }

    private fun encodePathSegment(value: String): String =
        encode(value).replace("+", "%20")

    private fun readBounded(stream: InputStream, maxBytes: Int): ByteArray? =
        stream.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                if (out.size() + n > maxBytes) return@use null
                out.write(buffer, 0, n)
            }
            out.toByteArray()
        }

    private fun cachedLyrics(key: String, nowMs: Long = System.currentTimeMillis()): String? {
        val raw = prefs.getString("lyrics_cache", null) ?: return null
        return try {
            val map = JSONObject(raw)
            when (val value = map.opt(key)) {
                is JSONObject -> {
                    val text = value.optString("text")
                    val savedMs = value.optLong("saved_ms", 0L)
                    val fresh = savedMs > 0L && nowMs >= savedMs && nowMs - savedMs <= LYRICS_CACHE_TTL_MS
                    if (fresh) text.takeIf { it.isNotBlank() } else null
                }
                is String -> value.takeIf { it.isNotBlank() }
                else -> null
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun cacheLyrics(key: String, lyrics: String) {
        try {
            val nowMs = System.currentTimeMillis()
            val map = prefs.getString("lyrics_cache", null)?.let {
                try {
                    JSONObject(it)
                } catch (_: Exception) {
                    JSONObject()
                }
            } ?: JSONObject()
            val keys = map.keys().asSequence().toList()
            for (existingKey in keys) {
                when (val value = map.opt(existingKey)) {
                    is String -> {
                        if (value.isNotBlank()) {
                            map.put(
                                existingKey,
                                JSONObject()
                                    .put("text", value)
                                    .put("saved_ms", nowMs),
                            )
                        } else {
                            map.remove(existingKey)
                        }
                    }
                    is JSONObject -> {
                        if (value.optString("text").isBlank()) map.remove(existingKey)
                    }
                    else -> map.remove(existingKey)
                }
            }
            map.put(
                key,
                JSONObject()
                    .put("text", lyrics)
                    .put("saved_ms", nowMs),
            )
            while (map.length() > LYRICS_CACHE_CAP) {
                val oldest = map.keys().asSequence()
                    .filter { it != key }
                    .minByOrNull { candidate ->
                        map.optJSONObject(candidate)?.optLong("saved_ms", 0L) ?: 0L
                    }
                    ?: break
                map.remove(oldest)
            }
            prefs.edit().putString("lyrics_cache", map.toString()).apply()
        } catch (_: Exception) {
        }
    }

    fun clearLyricsCache() {
        prefs.edit().remove("lyrics_cache").apply()
    }

    fun autoLyricsEnabled(): Boolean = prefs.getBoolean("auto_lyrics", true)

    fun setAutoLyricsEnabled(enabled: Boolean) {
        prefs.edit().putBoolean("auto_lyrics", enabled).apply()
    }

    fun localPathForUri(uri: String): String? {
        if (uri.isBlank()) return null
        return try {
            val parsed = Uri.parse(uri)
            when (parsed.scheme?.lowercase()) {
                "file" -> parsed.path?.takeIf { it.isNotBlank() }
                "content" -> queryMediaStorePath(parsed)
                null -> parsed.path?.takeIf { it.isNotBlank() && File(it).isFile }
                else -> null
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun queryMediaStorePath(uri: Uri): String? {
        return try {
            context.contentResolver.query(
                uri,
                arrayOf(MediaStore.Audio.Media.DATA),
                null,
                null,
                null,
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return@use null
                val column = cursor.getColumnIndex(MediaStore.Audio.Media.DATA)
                if (column < 0) return@use null
                cursor.getString(column)?.takeIf { it.isNotBlank() && File(it).isFile }
            }
        } catch (_: Exception) {
            null
        }
    }

    fun loadLocalTracks(): List<Track> {
        val projection = arrayOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.GENRE,
            MediaStore.Audio.Media.YEAR,
            MediaStore.Audio.Media.DURATION,
            MediaStore.Audio.Media.DATA,
        )
        val selection = "${MediaStore.Audio.Media.IS_MUSIC} != 0"
        val out = mutableListOf<Track>()
        val cursor: Cursor? = context.contentResolver.query(
            MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
            projection,
            selection,
            null,
            "${MediaStore.Audio.Media.TITLE} ASC",
        )
        cursor?.use { c ->
            val idCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media._ID)
            val titleCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.TITLE)
            val artistCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.ARTIST)
            val albumCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM)
            val genreCol = c.getColumnIndex(MediaStore.Audio.Media.GENRE)
            val yearCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.YEAR)
            val durCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.DURATION)
            val dataCol = c.getColumnIndexOrThrow(MediaStore.Audio.Media.DATA)
            while (c.moveToNext()) {
                val id = c.getLong(idCol)
                val path = c.getString(dataCol) ?: continue
                val trackId = stableId(path)
                val uri = ContentUris.withAppendedId(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI, id)
                out += Track(
                    id = trackId,
                    title = c.getString(titleCol) ?: path.substringAfterLast('/'),
                    artist = c.getString(artistCol) ?: "Unknown artist",
                    album = c.getString(albumCol) ?: "Unknown album",
                    genre = if (genreCol >= 0) c.getString(genreCol) ?: "" else "",
                    year = c.getInt(yearCol),
                    durationMs = c.getLong(durCol),
                    rating = ratingOf(trackId),
                    playCount = playCountOf(trackId),
                    uri = uri.toString(),
                    path = path,
                )
            }
        }
        return out
    }

    fun uriFor(track: Track): Uri = Uri.parse(track.uri)

    private fun stableId(path: String): String {
        var h = 0xcbf29ce484222325uL.toLong()
        for (b in path.replace('\\', '/').toByteArray(Charsets.UTF_8)) {
            h = (h xor (b.toLong() and 0xff))
            h *= 0x100000001b3L
        }
        return java.lang.Long.toHexString(h)
    }

    fun ratingOf(id: String): Int = prefs.getInt("rating:$id", 0)
    fun setRating(id: String, rating: Int) {
        prefs.edit().putInt("rating:$id", rating.coerceIn(0, 5)).apply()
    }

    fun playCountOf(id: String): Int = prefs.getInt("plays:$id", 0)
    fun recordPlay(id: String) {
        prefs.edit().putInt("plays:$id", playCountOf(id) + 1).apply()
    }

    fun playlists(): List<Playlist> {
        val text = prefs.getString("playlists", "[]") ?: "[]"
        val arr = JSONArray(text)
        return (0 until arr.length()).mapNotNull { i ->
            val o = arr.optJSONObject(i) ?: return@mapNotNull null
            Playlist(
                id = o.optString("id"),
                name = o.optString("name"),
                trackIds = o.optJSONArray("track_ids")?.let { list ->
                    (0 until list.length()).map { list.optString(it) }
                } ?: emptyList(),
                auto = o.optBoolean("auto"),
            )
        }
    }

    fun savePlaylists(playlists: List<Playlist>) {
        val arr = JSONArray()
        playlists.forEach { p ->
            val ids = JSONArray()
            p.trackIds.forEach { ids.put(it) }
            arr.put(
                JSONObject()
                    .put("id", p.id)
                    .put("name", p.name)
                    .put("auto", p.auto)
                    .put("track_ids", ids),
            )
        }
        prefs.edit().putString("playlists", arr.toString()).apply()
    }

    fun radioStations(): List<RadioStation> {
        val stored = prefs.getString("radio", null)
        if (stored != null) {
            val arr = JSONArray(stored)
            return (0 until arr.length()).mapNotNull { i ->
                val o = arr.optJSONObject(i) ?: return@mapNotNull null
                RadioStation(
                    id = o.optString("id"),
                    name = o.optString("name"),
                    url = o.optString("url"),
                    genre = o.optString("genre"),
                    country = o.optString("country"),
                    bitrate = o.optInt("bitrate"),
                )
            }
        }
        return defaultStations().also { saveRadioStations(it) }
    }

    fun saveRadioStations(stations: List<RadioStation>) {
        val arr = JSONArray()
        stations.forEach { s ->
            arr.put(
                JSONObject()
                    .put("id", s.id)
                    .put("name", s.name)
                    .put("url", s.url)
                    .put("genre", s.genre)
                    .put("country", s.country)
                    .put("bitrate", s.bitrate),
            )
        }
        prefs.edit().putString("radio", arr.toString()).apply()
    }

    fun radioFavorites(): Set<String> {
        val set = prefs.getStringSet("radio_favorites", emptySet()) ?: emptySet()
        return set.toSet()
    }

    fun toggleRadioFavorite(id: String): Set<String> {
        val set = radioFavorites().toMutableSet()
        if (!set.add(id)) set.remove(id)
        prefs.edit().putStringSet("radio_favorites", set).apply()
        return set
    }

    fun syncConfig(): SyncConfig = SyncConfig(
        host = prefs.getString("sync_host", "") ?: "",
        port = prefs.getInt("sync_port", 4783),
        token = prefs.getString("sync_token", "") ?: "",
    )

    fun saveSyncConfig(config: SyncConfig) {
        prefs.edit()
            .putString("sync_host", config.host.trim())
            .putInt("sync_port", config.port)
            .putString("sync_token", config.token.trim())
            .apply()
    }

    fun skinMode(): String = prefs.getString("skin", SkinMode.MODERN.name) ?: SkinMode.MODERN.name
    fun setSkinMode(mode: String) { prefs.edit().putString("skin", mode).apply() }

    fun lastDestination(): String = prefs.getString("last_destination", "LIBRARY") ?: "LIBRARY"
    fun setLastDestination(name: String) { prefs.edit().putString("last_destination", name).apply() }
    fun flush() { prefs.edit().commit() }

    fun customSkin(): SkinPalette {
        val json = prefs.getString("custom_skin", null) ?: return SkinPalette()
        return SkinPaletteCodec.parse(json) ?: SkinPalette()
    }

    fun setCustomSkin(palette: SkinPalette) {
        prefs.edit().putString("custom_skin", SkinPaletteCodec.toJson(palette)).apply()
    }

    fun customSkins(): List<SkinPalette> {
        val json = prefs.getString("custom_skins", null) ?: return listOf(customSkin())
        return try {
            val arr = JSONArray(json)
            (0 until arr.length()).mapNotNull { i ->
                val obj = arr.optJSONObject(i) ?: return@mapNotNull null
                SkinPaletteCodec.parse(obj.toString())
            }
        } catch (_: Exception) {
            listOf(customSkin())
        }
    }

    fun saveCustomSkins(skins: List<SkinPalette>) {
        val unique = LinkedHashMap<String, SkinPalette>()
        for (skin in skins) {
            unique[skin.name] = skin
        }
        val arr = JSONArray()
        unique.values.take(MAX_CUSTOM_SKINS).forEach { skin ->
            arr.put(JSONObject(SkinPaletteCodec.toJson(skin)))
        }
        prefs.edit().putString("custom_skins", arr.toString()).apply()
    }

    fun addCustomSkin(palette: SkinPalette) {
        val updated = customSkins().filterNot { it.name == palette.name } + palette
        saveCustomSkins(updated.takeLast(MAX_CUSTOM_SKINS))
        setCustomSkin(palette)
    }

    fun applySyncPayload(payload: SyncPayload) {
        // Merge synced ratings and play counts into local tracks.
        payload.tracks.forEach { t ->
            if (ratingOf(t.id) == 0 && t.rating > 0) setRating(t.id, t.rating)
        }
        if (payload.playlists.isNotEmpty()) savePlaylists(payload.playlists)
        if (payload.radio.isNotEmpty()) saveRadioStations(payload.radio)
        if (payload.radioFavorites.isNotEmpty()) {
            prefs.edit().putStringSet("radio_favorites", payload.radioFavorites.toSet()).apply()
        }
        if (payload.skins.isNotEmpty()) {
            saveCustomSkins(payload.skins)
            setCustomSkin(payload.skins.first())
        }
    }

    fun defaultStations(): List<RadioStation> = listOf(
        RadioStation(stableId("https://ice1.somafm.com/groovesalad-128-mp3"), "SomaFM Groove Salad", "https://ice1.somafm.com/groovesalad-128-mp3", "Ambient / Downtempo", "US"),
        RadioStation(stableId("https://ice1.somafm.com/dronezone-128-mp3"), "SomaFM Drone Zone", "https://ice1.somafm.com/dronezone-128-mp3", "Ambient", "US"),
        RadioStation(stableId("https://stream.radioparadise.com/mp3-192"), "Radio Paradise", "https://stream.radioparadise.com/mp3-192", "Eclectic Rock", "US"),
        RadioStation(stableId("https://live.wostreaming.net/direct/knkx-jazz24-ibc1"), "Jazz24", "https://live.wostreaming.net/direct/knkx-jazz24-ibc1", "Jazz", "US"),
        RadioStation(stableId("https://icecast.radiofrance.fr/fip-midfi.mp3"), "FIP", "https://icecast.radiofrance.fr/fip-midfi.mp3", "Eclectic", "FR"),
        RadioStation(stableId("https://stream-relay-geo.ntslive.net/stream"), "NTS Radio 1", "https://stream-relay-geo.ntslive.net/stream", "Eclectic", "GB"),
    )

    fun radioBrowserSearch(name: String, tag: String): List<RadioStation> {
        val q = mutableListOf("hidebroken=true", "order=votes", "reverse=true", "limit=40")
        if (name.isNotBlank()) q += "name=${encode(name.trim())}"
        if (tag.isNotBlank()) q += "tag=${encode(tag.trim())}"
        val url = "https://de1.api.radio-browser.info/json/stations/search?" + q.joinToString("&")
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 10_000
            readTimeout = 15_000
            setRequestProperty("User-Agent", "SoundGiraffe/0.1")
        }
        val text = conn.inputStream.bufferedReader().use { it.readText() }
        conn.disconnect()
        val arr = JSONArray(text)
        return (0 until arr.length()).mapNotNull { i ->
            val o = arr.optJSONObject(i) ?: return@mapNotNull null
            val stream = o.optString("url_resolved").ifBlank { o.optString("url") }
            if (!stream.startsWith("http")) return@mapNotNull null
            RadioStation(
                id = stableId(stream),
                name = o.optString("name"),
                url = stream,
                genre = o.optString("tags"),
                country = o.optString("country"),
                bitrate = o.optInt("bitrate"),
            )
        }
    }

    private fun encode(s: String): String = java.net.URLEncoder.encode(s, "UTF-8")

    companion object {
        fun normalizeArtworkUrl(url: String): String = normalizeArtworkUrlImpl(url)

        fun artworkCacheKey(artist: String, album: String): String = artworkCacheKeyImpl(artist, album)

        private const val ARTWORK_CACHE_CAP = 8
        private const val REMOTE_ARTWORK_CACHE_CAP = 8
        private const val MAX_ARTWORK_BYTES = 8 * 1024 * 1024
        private const val MAX_LYRICS_RESPONSE_BYTES = 512 * 1024
        private const val LYRICS_CACHE_CAP = 32
        private const val MAX_CUSTOM_SKINS = 32
        private const val COVER_CACHE_DIR = "covers"
        private const val MAX_COVER_CACHE_FILES = 32
    }
}
