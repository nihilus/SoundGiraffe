package com.soundgiraffe.app.data

import com.soundgiraffe.app.ui.PlayerSnapshot
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.SocketTimeoutException
import java.net.URL
import java.net.URLEncoder
import java.nio.charset.StandardCharsets

private const val FILE_BUFFER_BYTES = 64 * 1024
private const val HEX_DIGITS = "0123456789ABCDEF"
private const val DISCOVERY_PORT = 4784
private const val DEFAULT_SYNC_PORT = 4783
private const val DISCOVERY_BUFFER_BYTES = 4096
private const val DISCOVERY_MIN_TIMEOUT_MS = 100
private const val DISCOVERY_MAX_TIMEOUT_MS = 10_000
private const val DISCOVERY_SLICE_MS = 200
private const val DISCOVERY_APP = "SoundGiraffe"
private const val DISCOVERY_PROBE = """{"app":"SoundGiraffe","probe":"SG_DISCOVER"}"""

data class DiscoveredDesktop(
    val device: String,
    val host: String,
    val port: Int,
)

/** Broadcasts a token-free probe on UDP 4784 (or unicasts to [targetHost]) and collects desktop replies. */
fun discoverDesktop(
    timeoutMs: Int = 1500,
    targetHost: String? = null,
): List<DiscoveredDesktop> {
    val boundedTimeout = timeoutMs.coerceIn(DISCOVERY_MIN_TIMEOUT_MS, DISCOVERY_MAX_TIMEOUT_MS)
    val deadline = System.nanoTime() + boundedTimeout.toLong() * 1_000_000L
    val socket = runCatching { DatagramSocket(0) }.getOrNull() ?: return emptyList()
    return try {
        runCatching { socket.broadcast = true }
        val host = targetHost?.trim()?.takeIf { it.isNotEmpty() }
        val address = runCatching {
            InetAddress.getByName(host ?: "255.255.255.255")
        }.getOrNull() ?: return emptyList()
        val probe = DISCOVERY_PROBE.toByteArray(StandardCharsets.US_ASCII)
        runCatching { socket.send(DatagramPacket(probe, probe.size, address, DISCOVERY_PORT)) }
        val buffer = ByteArray(DISCOVERY_BUFFER_BYTES)
        val found = LinkedHashMap<String, DiscoveredDesktop>()
        while (System.nanoTime() < deadline) {
            val remainingMs = (deadline - System.nanoTime()) / 1_000_000L
            socket.soTimeout = remainingMs.coerceIn(1L, DISCOVERY_SLICE_MS.toLong()).toInt()
            val packet = DatagramPacket(buffer, buffer.size)
            try {
                socket.receive(packet)
            } catch (e: SocketTimeoutException) {
                continue
            } catch (e: IOException) {
                break
            }
            val text = String(packet.data, packet.offset, packet.length, StandardCharsets.UTF_8)
            val desktop = parseDesktopReply(text, packet.address.hostAddress) ?: continue
            found["${desktop.host}:${desktop.port}"] = desktop
        }
        found.values.toList()
    } catch (e: Exception) {
        emptyList()
    } finally {
        socket.close()
    }
}

private fun parseDesktopReply(text: String, senderHost: String?): DiscoveredDesktop? {
    val obj = runCatching { JSONObject(text) }.getOrNull() ?: return null
    if (obj.optString("app") != DISCOVERY_APP) return null
    val port = obj.optInt("port", DEFAULT_SYNC_PORT).takeIf { it in 1..65535 } ?: return null
    val host = obj.optString("host").ifBlank { senderHost.orEmpty() }.trim()
    if (host.isBlank()) return null
    return DiscoveredDesktop(
        device = obj.optString("device").ifBlank { host },
        host = host,
        port = port,
    )
}

/** HTTP client for the desktop SoundGiraffe sync API (Bearer token auth). */
class SyncClient(private val config: SyncConfig) {
    companion object {
        const val MAX_TRACK_BYTES: Long = 256L * 1024 * 1024

        fun discoverDesktop(timeoutMs: Int = 1500): List<DiscoveredDesktop> =
            com.soundgiraffe.app.data.discoverDesktop(timeoutMs)
    }

    /** Unicast discovery to the configured desktop host. */
    fun discoverDesktop(timeoutMs: Int = 1500): List<DiscoveredDesktop> =
        com.soundgiraffe.app.data.discoverDesktop(timeoutMs, config.host)

    private val baseUrl: String
        get() = "http://${config.host.trim().trimEnd('/')}:${config.port}/api/v1"

    fun ping(): JSONObject = request("GET", "/ping", null)

    fun fetchLibrary(): SyncPayload {
        val root = request("GET", "/library", null)
        val tracks = root.optJSONArray("tracks").orEmpty().map { json ->
            Track(
                id = json.optString("id"),
                title = json.optString("title"),
                artist = json.optString("artist"),
                album = json.optString("album"),
                genre = json.optString("genre"),
                year = json.optInt("year"),
                durationMs = json.optLong("duration_ms"),
                rating = json.optInt("rating"),
                playCount = json.optInt("play_count"),
                uri = json.optString("path"),
                path = json.optString("path"),
            )
        }
        val playlists = root.optJSONArray("playlists").orEmpty().map { json ->
            Playlist(
                id = json.optString("id"),
                name = json.optString("name"),
                trackIds = json.optJSONArray("track_ids").strings(),
                auto = json.optJSONObject("auto") != null,
            )
        }
        val radio = root.optJSONArray("radio").orEmpty().map { json ->
            RadioStation(
                id = json.optString("id"),
                name = json.optString("name"),
                url = json.optString("url"),
                genre = json.optString("genre"),
                country = json.optString("country"),
                bitrate = json.optInt("bitrate"),
            )
        }
        val favorites = root.optJSONArray("radio_favorites").strings()
        val skins = root.optJSONArray("skins").orEmpty().map { json ->
            val p = json.optJSONObject("palette") ?: return@map SkinPalette()
            SkinPalette(
                name = p.optString("name", "Winamp Classic"),
                author = p.optString("author"),
                dark = p.optBoolean("dark"),
                chrome = p.optString("chrome", "#6E727A"),
                panel = p.optString("panel", "#5A5E66"),
                raised = p.optString("raised", "#8A8F98"),
                lcd_bg = p.optString("lcd_bg", "#0A120A"),
                lcd_fg = p.optString("lcd_fg", "#5BEB5B"),
                accent = p.optString("accent", "#7AD86E"),
                text = p.optString("text", "#F2F2EE"),
                bevel_light = p.optString("bevel_light", "#B4BAC2"),
                bevel_dark = p.optString("bevel_dark", "#363940"),
            )
        }
        val now = root.optJSONObject("now_playing")
        val nowPlaying = NowPlayingState(
            trackId = now?.optString("track_id") ?: "",
            title = now?.optString("title") ?: "",
            artist = now?.optString("artist") ?: "",
            album = now?.optString("album") ?: "",
            positionMs = now?.optLong("position_ms") ?: 0L,
            durationMs = now?.optLong("duration_ms") ?: 0L,
            playing = now?.optBoolean("playing") ?: false,
            source = now?.optString("source") ?: "",
        )
        return SyncPayload(tracks, playlists, radio, favorites, skins, nowPlaying)
    }

    fun pushRating(trackId: String, rating: Int): JSONObject =
        request("POST", "/rating", JSONObject().put("id", trackId).put("rating", rating))

    fun pushPlayCount(trackId: String, delta: Int = 1): JSONObject =
        request("POST", "/playcount", JSONObject().put("id", trackId).put("delta", delta))

    fun pushPlaylist(name: String, trackIds: List<String>): JSONObject {
        val arr = JSONArray()
        trackIds.forEach { arr.put(it) }
        return request("POST", "/playlist", JSONObject().put("name", name).put("track_ids", arr))
    }

    fun deletePlaylist(id: String): JSONObject = request("DELETE", "/playlist?id=$id", null)

    fun pushStation(station: RadioStation): JSONObject {
        val s = JSONObject()
            .put("id", station.id)
            .put("name", station.name)
            .put("url", station.url)
            .put("genre", station.genre)
            .put("country", station.country)
        return request("POST", "/radio", JSONObject().put("station", s))
    }

    fun pushNowPlaying(state: NowPlayingState): JSONObject = request(
        "POST",
        "/nowplaying",
        JSONObject()
            .put("track_id", state.trackId)
            .put("title", state.title)
            .put("artist", state.artist)
            .put("album", state.album)
            .put("position_ms", state.positionMs)
            .put("duration_ms", state.durationMs)
            .put("playing", state.playing)
            .put("source", state.source),
    )

    fun pushCurrentNowPlaying(state: PlayerSnapshot): JSONObject {
        val source = when {
            state.uri.startsWith("http://", ignoreCase = true) ||
                state.uri.startsWith("https://", ignoreCase = true) -> "radio"
            state.mediaId.isNotBlank() -> "library"
            else -> state.uri
        }
        return pushNowPlaying(
            NowPlayingState(
                trackId = state.mediaId,
                title = state.title,
                artist = state.artist,
                album = state.album,
                positionMs = state.positionMs.coerceAtLeast(0L),
                durationMs = state.durationMs.coerceAtLeast(0L),
                playing = state.isPlaying,
                source = source,
            ),
        )
    }

    fun fetchSyncState(): JSONObject = request("GET", "/sync/state", null)

    fun pushDelta(payload: JSONObject): JSONObject = request("POST", "/sync/delta", payload)

    /** Downloads audio bytes with Range resume; partial files stay on disk for the next attempt. */
    fun downloadTrack(
        trackId: String,
        dest: File,
        onProgress: ((Long, Long) -> Unit)? = null,
    ): File {
        val path = "/files/${encodeSegment(trackId)}"
        var resumeAt = if (dest.isFile) dest.length() else 0L
        if (resumeAt >= MAX_TRACK_BYTES) {
            throw IOException("Track $trackId exceeds $MAX_TRACK_BYTES bytes")
        }
        var attempts = 0
        while (attempts++ < 2) {
            val conn = openFileConnection("GET", path)
            if (resumeAt > 0) conn.setRequestProperty("Range", "bytes=$resumeAt-")
            try {
                val code = conn.responseCode
                if (code == 416) {
                    if (!dest.delete()) throw IOException("Cannot restart download of $dest")
                    resumeAt = 0L
                    continue
                }
                if (code != 200 && code != 206) {
                    throw IOException("Download HTTP $code: ${errorText(conn)}")
                }
                val append = code == 206
                val start = if (append) resumeAt else 0L
                val contentLength = conn.contentLengthLong
                val total = if (append) {
                    conn.getHeaderField("Content-Range")
                        ?.substringAfter("/", missingDelimiterValue = "")
                        ?.toLongOrNull()
                        ?: (start + contentLength.coerceAtLeast(0L))
                } else {
                    contentLength
                }
                if (total > MAX_TRACK_BYTES || start + contentLength > MAX_TRACK_BYTES) {
                    throw IOException("Track $trackId exceeds $MAX_TRACK_BYTES bytes")
                }
                if (append && total in 0..start) {
                    if (!dest.delete()) throw IOException("Cannot restart download of $dest")
                    resumeAt = 0L
                    continue
                }
                dest.parentFile?.mkdirs()
                var written = start
                onProgress?.invoke(written, total)
                conn.inputStream.use { input ->
                    FileOutputStream(dest, append).use { output ->
                        val buffer = ByteArray(FILE_BUFFER_BYTES)
                        while (true) {
                            val chunk = (MAX_TRACK_BYTES - written + 1)
                                .coerceAtMost(buffer.size.toLong()).toInt()
                            val n = input.read(buffer, 0, chunk)
                            if (n < 0) break
                            if (written + n > MAX_TRACK_BYTES) {
                                output.close()
                                dest.delete()
                                throw IOException("Track $trackId exceeds $MAX_TRACK_BYTES bytes")
                            }
                            output.write(buffer, 0, n)
                            written += n
                            onProgress?.invoke(written, total)
                        }
                        output.flush()
                    }
                }
                return dest
            } finally {
                conn.disconnect()
            }
        }
        throw IOException("Download failed for track $trackId")
    }

    fun uploadTrack(trackId: String, file: File, meta: Map<String, String>): JSONObject {
        if (!file.isFile) throw IOException("Missing file: ${file.absolutePath}")
        val size = file.length()
        if (size > MAX_TRACK_BYTES) throw IOException("File exceeds $MAX_TRACK_BYTES bytes")
        val conn = openFileConnection("POST", "/files/${encodeSegment(trackId)}")
        conn.doOutput = true
        conn.setFixedLengthStreamingMode(size)
        conn.setRequestProperty("Content-Type", "application/octet-stream")
        val headers = linkedMapOf(
            "X-SG-Ext" to metaValue(meta, "ext").ifBlank { file.extension },
            "X-SG-Title" to metaValue(meta, "title"),
            "X-SG-Artist" to metaValue(meta, "artist"),
            "X-SG-Album" to metaValue(meta, "album"),
            "X-SG-Genre" to metaValue(meta, "genre"),
            "X-SG-Year" to metaValue(meta, "year"),
        )
        headers.forEach { (key, value) -> conn.setRequestProperty(key, headerValue(value)) }
        try {
            FileInputStream(file).use { input ->
                conn.outputStream.use { output -> input.copyTo(output, FILE_BUFFER_BYTES) }
            }
            val code = conn.responseCode
            val text = (if (code in 200..299) conn.inputStream else conn.errorStream)
                ?.bufferedReader(StandardCharsets.UTF_8)?.use { it.readText() } ?: ""
            if (code !in 200..299) {
                throw IOException("Upload HTTP $code: ${text.take(200)}")
            }
            return JSONObject(text.ifBlank { "{}" })
        } finally {
            conn.disconnect()
        }
    }

    private fun openFileConnection(method: String, path: String): HttpURLConnection {
        val conn = URL(baseUrl + path).openConnection() as HttpURLConnection
        conn.connectTimeout = 10_000
        conn.readTimeout = 60_000
        conn.requestMethod = method
        conn.setRequestProperty("Authorization", "Bearer ${config.token}")
        return conn
    }

    private fun errorText(conn: HttpURLConnection): String =
        conn.errorStream?.bufferedReader(StandardCharsets.UTF_8)?.use { it.readText() }?.take(200)
            ?: ""

    private fun encodeSegment(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    private fun metaValue(meta: Map<String, String>, key: String): String {
        val header = "X-SG-" + key.replaceFirstChar { it.uppercaseChar() }
        return meta.entries.firstOrNull {
            it.key.equals(key, ignoreCase = true) || it.key.equals(header, ignoreCase = true)
        }?.value ?: ""
    }

    /** Percent-encode so non-ASCII metadata survives HttpURLConnection's Latin-1 headers. */
    private fun headerValue(value: String): String = buildString {
        for (b in value.toByteArray(StandardCharsets.UTF_8)) {
            val c = b.toInt() and 0xff
            if (c in 0x41..0x5a || c in 0x61..0x7a || c in 0x30..0x39 ||
                c == '-'.code || c == '_'.code || c == '.'.code || c == '~'.code
            ) {
                append(c.toChar())
            } else {
                append('%')
                append(HEX_DIGITS[c ushr 4])
                append(HEX_DIGITS[c and 0x0f])
            }
        }
    }

    private fun request(method: String, path: String, body: JSONObject?): JSONObject {
        val conn = URL(baseUrl + path).openConnection() as HttpURLConnection
        conn.connectTimeout = 8_000
        conn.readTimeout = 15_000
        conn.requestMethod = method
        conn.setRequestProperty("Authorization", "Bearer ${config.token}")
        if (body != null) {
            conn.doOutput = true
            conn.setRequestProperty("Content-Type", "application/json")
            val bytes = body.toString().toByteArray(StandardCharsets.UTF_8)
            conn.outputStream.use { it.write(bytes) }
        }
        val code = conn.responseCode
        val stream = if (code in 200..299) conn.inputStream else conn.errorStream
        val text = stream?.bufferedReader(StandardCharsets.UTF_8)?.use { it.readText() } ?: "{}"
        conn.disconnect()
        if (code !in 200..299) {
            throw IOException("Sync HTTP $code: ${text.take(200)}")
        }
        return JSONObject(text)
    }
}

data class SyncPayload(
    val tracks: List<Track>,
    val playlists: List<Playlist>,
    val radio: List<RadioStation>,
    val radioFavorites: List<String>,
    val skins: List<SkinPalette>,
    val nowPlaying: NowPlayingState,
)

private fun JSONArray?.orEmpty(): List<JSONObject> =
    if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }

private fun JSONArray?.strings(): List<String> =
    if (this == null) emptyList() else (0 until length()).map { optString(it) }
