package com.soundgiraffe.app.data

import android.content.ContentValues
import android.content.Context
import android.content.SharedPreferences
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URL
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

data class PeerInfo(val device: String, val host: String, val port: Int)

data class PeerSyncSummary(
    var peerDevice: String = "",
    var tracksReceived: Int = 0,
    var filesReceived: Int = 0,
    var bytesReceived: Long = 0L,
    var playlistsReceived: Int = 0,
    var stationsReceived: Int = 0,
    var ratingsReceived: Int = 0,
    var filesSent: Int = 0,
    var bytesSent: Long = 0L,
    var conflicts: Int = 0,
    val errors: MutableList<String> = mutableListOf(),
)

data class PeerRequestLine(val method: String, val target: String, val version: String)

sealed class PeerRangeResult {
    data class Partial(val start: Long, val end: Long) : PeerRangeResult()
    object BadRequest : PeerRangeResult()
    object NotSatisfiable : PeerRangeResult()
}

/** Sync v1 HTTP/1.1 peer server and client over phone-to-phone Wi-Fi/LAN. */
object PeerWifiSync {
    const val PEER_PORT = 4785
    const val DISCOVERY_PORT = 4786
    const val API_VERSION = 1
    const val MAX_HEADER_BYTES = 32 * 1024
    const val MAX_JSON_BYTES = 1024 * 1024
    const val MAX_UPLOAD_BYTES = 128L * 1024 * 1024
    const val MAX_TRACK_BYTES = 128L * 1024 * 1024
    const val MAX_CONCURRENT = 8
    const val MAX_DISCOVERY_DATAGRAM = 4096
    const val DISCOVERY_PROBE = "SG_PEER_DISCOVER"
    const val DISCOVERY_APP = "SoundGiraffe"

    private const val MAX_ID_LEN = 128
    private const val MAX_HEADER_LINES = 128
    private const val MAX_PREFS_JSON_BYTES = 1024 * 1024
    private const val MAX_DELTA_ITEMS = 2000
    private const val CHUNK_BYTES = 64 * 1024
    private const val SOCKET_TIMEOUT_MS = 15_000
    private const val STREAM_TIMEOUT_MS = 60_000
    private const val CONNECT_TIMEOUT_MS = 8_000
    private const val DISCOVERY_SLICE_MS = 200
    private const val SGPL_WIRE_FORMAT = "sgpl"
    private const val HEX_DIGITS = "0123456789ABCDEF"
    private const val PREFS_TIMESTAMPS = "wifi_peer_metadata_timestamps"
    private const val PREFS_OVERLAY = "wifi_peer_synced_tracks"
    private const val PREFS_LIBRARY_REVISION = "wifi_peer_library_revision"
    private const val PREFS_PLAYLIST_REVISION = "wifi_peer_playlist_revision"
    private const val PREFS_PUSHED_PLAYS = "wifi_peer_pushed_plays"
    private const val PREFS_UPLOADED_FILES = "wifi_peer_uploaded_files"
    private const val PREFS_KNOWN_PLAYLISTS = "wifi_peer_known_playlists"

    private val stateLock = Any()
    private val audioExtensions = setOf("mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "aiff", "aif", "wma")

    fun parseDiscoveryReply(text: String, senderHost: String?): PeerInfo? {
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_DISCOVERY_DATAGRAM) return null
        val obj = runCatching { JSONObject(text) }.getOrNull() ?: return null
        if (obj.optString("app") != DISCOVERY_APP) return null
        if (obj.optInt("api_version", -1) != API_VERSION) return null
        val port = obj.optInt("port", -1).takeIf { it in 1..65535 } ?: return null
        val host = obj.optString("host").ifBlank { senderHost.orEmpty() }.trim()
        if (host.isBlank()) return null
        return PeerInfo(
            device = obj.optString("device").ifBlank { host }.take(MAX_ID_LEN),
            host = host,
            port = port,
        )
    }

    fun parseRequestLine(line: String): PeerRequestLine? {
        val tokens = line.trimEnd('\r', '\n').trim().split(Regex("\\s+"))
        if (tokens.size != 3) return null
        val (method, target, version) = tokens
        if (method.isEmpty() || !method.all { it in 'A'..'Z' }) return null
        if (!target.startsWith("/")) return null
        if (version != "HTTP/1.1" && version != "HTTP/1.0") return null
        return PeerRequestLine(method, target, version)
    }

    fun requestPath(target: String): String = target.substringBefore('?', target)

    fun requestQuery(target: String): String =
        if (target.indexOf('?') >= 0) target.substringAfter('?') else ""

    fun parseRange(range: String, total: Long): PeerRangeResult {
        val spec = range.removePrefix("bytes=").trim()
        if (range.isEmpty() || !range.startsWith("bytes=") || spec.isEmpty() || spec.contains(',')) {
            return PeerRangeResult.BadRequest
        }
        val parts = spec.split('-', limit = 2)
        if (parts.size != 2) return PeerRangeResult.BadRequest
        val startText = parts[0]
        val endText = parts[1]
        if (startText.isEmpty()) {
            val suffix = endText.toLongOrNull() ?: return PeerRangeResult.BadRequest
            if (suffix < 0L) return PeerRangeResult.BadRequest
            if (suffix == 0L) return PeerRangeResult.BadRequest
            if (total <= 0L) return PeerRangeResult.NotSatisfiable
            return PeerRangeResult.Partial(total - suffix.coerceAtMost(total), total - 1L)
        }
        val start = startText.toLongOrNull() ?: return PeerRangeResult.BadRequest
        val end = if (endText.isEmpty()) {
            total - 1L
        } else {
            (endText.toLongOrNull() ?: return PeerRangeResult.BadRequest).coerceAtMost(total - 1L)
        }
        if (total <= 0L || start > end || start >= total) return PeerRangeResult.NotSatisfiable
        return PeerRangeResult.Partial(start, end)
    }

    fun isSafeTrackId(id: String): Boolean =
        id.isNotEmpty() && id.length <= MAX_ID_LEN &&
            id.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' || it == '_' }

    fun isSafeExtension(ext: String): Boolean =
        ext.isNotEmpty() && ext.length <= 8 && ext.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' }

    fun isSafePath(path: String, allowedRoot: File): Boolean {
        if (path.isBlank() || path.indexOf('\u0000') >= 0) return false
        if (path.replace('\\', '/').split('/').any { it == ".." }) return false
        val candidate = File(path)
        if (Files.isSymbolicLink(candidate.toPath())) return false
        val root = allowedRoot.canonicalFile.path
        val resolved = candidate.canonicalFile.path
        return resolved == root || resolved.startsWith(root + File.separator)
    }

    fun safeTrackFile(baseDir: File, id: String, ext: String): File? {
        if (!isSafeTrackId(id) || !isSafeExtension(ext)) return null
        val file = File(baseDir, "$id.${ext.lowercase()}")
        if (!isSafePath(file.absolutePath, baseDir)) return null
        return if (file.canonicalFile.parentFile == baseDir.canonicalFile) file else null
    }

    fun shouldApplyTimestamp(incomingMs: Long, storedMs: Long): Boolean =
        incomingMs > 0L && incomingMs >= storedMs

    fun constantTimeEquals(a: String, b: String): Boolean {
        val left = a.toByteArray(StandardCharsets.UTF_8)
        val right = b.toByteArray(StandardCharsets.UTF_8)
        if (left.size != right.size) return false
        var diff = 0
        for (i in left.indices) diff = diff or (left[i].toInt() xor right[i].toInt())
        return diff == 0
    }

    fun decodeHeaderValue(raw: String): String {
        val bytes = raw.toByteArray(StandardCharsets.ISO_8859_1)
        val hasPercent = bytes.contains('%'.code.toByte())
        val out = ByteArrayOutputStream(bytes.size)
        var i = 0
        while (i < bytes.size) {
            if (bytes[i] == '%'.code.toByte() && i + 2 < bytes.size) {
                val hex = String(bytes, i + 1, 2, StandardCharsets.US_ASCII)
                val value = hex.toIntOrNull(16)
                if (value != null) {
                    out.write(value)
                    i += 3
                    continue
                }
            }
            if (hasPercent && bytes[i] == '+'.code.toByte()) out.write(' '.code)
            else out.write(bytes[i].toInt())
            i++
        }
        return String(out.toByteArray(), StandardCharsets.UTF_8)
    }

    fun encodeHeaderValue(value: String): String = buildString {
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

    fun discoverPeers(timeoutMs: Int = 1500): List<PeerInfo> {
        val boundedTimeout = timeoutMs.coerceIn(100, 10_000)
        val deadline = System.nanoTime() + boundedTimeout.toLong() * 1_000_000L
        val socket = runCatching { DatagramSocket(0) }.getOrNull() ?: return emptyList()
        return try {
            runCatching { socket.broadcast = true }
            val address = runCatching { InetAddress.getByName("255.255.255.255") }.getOrNull()
                ?: return emptyList()
            val probe = DISCOVERY_PROBE.toByteArray(StandardCharsets.US_ASCII)
            runCatching { socket.send(DatagramPacket(probe, probe.size, address, DISCOVERY_PORT)) }
            val buffer = ByteArray(MAX_DISCOVERY_DATAGRAM + 1)
            val found = LinkedHashMap<String, PeerInfo>()
            while (System.nanoTime() < deadline) {
                val remainingMs = (deadline - System.nanoTime()) / 1_000_000L
                socket.soTimeout = remainingMs.coerceIn(1L, DISCOVERY_SLICE_MS.toLong()).toInt()
                val packet = DatagramPacket(buffer, buffer.size)
                try {
                    socket.receive(packet)
                } catch (_: SocketTimeoutException) {
                    continue
                } catch (_: IOException) {
                    break
                }
                if (packet.length > MAX_DISCOVERY_DATAGRAM) continue
                val text = String(packet.data, packet.offset, packet.length, StandardCharsets.UTF_8)
                val peer = parseDiscoveryReply(text, packet.address.hostAddress) ?: continue
                found["${peer.host}:${peer.port}"] = peer
            }
            found.values.toList()
        } catch (_: Exception) {
            emptyList()
        } finally {
            socket.close()
        }
    }

    /** Starts the HTTP peer server; closing the returned [ServerSocket] stops it. */
    fun startServer(
        repository: LibraryRepository,
        pairingToken: String,
        onStatus: (String) -> Unit,
    ): ServerSocket {
        val server = ServerSocket()
        server.reuseAddress = true
        server.bind(InetSocketAddress(InetAddress.getByName("0.0.0.0"), PEER_PORT))
        val stopped = AtomicBoolean(false)
        val active = AtomicInteger(0)
        val clients = Collections.newSetFromMap(ConcurrentHashMap<Socket, Boolean>())
        val discoverySocket = startDiscoveryResponder(repository, stopped, onStatus)
        val acceptThread = Thread({
            status(onStatus, "Wi-Fi peer server listening on 0.0.0.0:$PEER_PORT")
            while (!stopped.get() && !server.isClosed) {
                val client = try {
                    server.accept()
                } catch (_: IOException) {
                    break
                } catch (_: Exception) {
                    break
                }
                if (active.incrementAndGet() > MAX_CONCURRENT) {
                    active.decrementAndGet()
                    closeQuietly(client)
                    continue
                }
                clients.add(client)
                val worker = Thread({
                    try {
                        handleConnection(client, repository, pairingToken, onStatus)
                    } catch (_: Exception) {
                    } finally {
                        clients.remove(client)
                        active.decrementAndGet()
                        closeQuietly(client)
                    }
                }, "sg-peer-http")
                worker.isDaemon = true
                worker.start()
            }
            stopped.set(true)
            clients.forEach(::closeQuietly)
            clients.clear()
            closeQuietly(discoverySocket)
            status(onStatus, "Wi-Fi peer server stopped")
        }, "sg-peer-accept")
        acceptThread.isDaemon = true
        acceptThread.start()
        return server
    }

    /** Fetches peer state, merges metadata, transfers missing audio and pushes the local delta. */
    fun syncWithPeer(
        host: String,
        port: Int,
        token: String,
        repository: LibraryRepository,
        onStatus: (String) -> Unit,
    ): Result<PeerSyncSummary> {
        val cleanHost = host.trim().trimEnd('/')
        if (cleanHost.isBlank() || cleanHost.any { it.isWhitespace() || it == '/' } ||
            port !in 1..65535 || token.isBlank()
        ) {
            return Result.failure(IOException("Invalid peer address or pairing token"))
        }
        return try {
            val baseUrl = "http://$cleanHost:$port/api/v1"
            val summary = runSync(baseUrl, token, repository, onStatus)
            Result.success(summary)
        } catch (e: Exception) {
            onStatus("Wi-Fi peer sync failed: ${e.message ?: "I/O error"}")
            Result.failure(IOException("Wi-Fi peer sync failed: ${e.message ?: "I/O error"}", e))
        }
    }


    private fun startDiscoveryResponder(
        repository: LibraryRepository,
        stopped: AtomicBoolean,
        onStatus: (String) -> Unit,
    ): DatagramSocket? {
        val udp = try {
            DatagramSocket(DISCOVERY_PORT).apply {
                broadcast = true
                soTimeout = DISCOVERY_SLICE_MS
            }
        } catch (_: Exception) {
            status(onStatus, "Wi-Fi peer discovery port $DISCOVERY_PORT unavailable")
            return null
        }
        val reply = JSONObject()
            .put("app", DISCOVERY_APP)
            .put("device", localDeviceName())
            .put("port", PEER_PORT)
            .put("api_version", API_VERSION)
            .toString().toByteArray(StandardCharsets.UTF_8)
        val thread = Thread({
            val buffer = ByteArray(MAX_DISCOVERY_DATAGRAM + 1)
            while (!stopped.get() && !udp.isClosed) {
                val packet = DatagramPacket(buffer, buffer.size)
                try {
                    udp.receive(packet)
                } catch (_: SocketTimeoutException) {
                    continue
                } catch (_: Exception) {
                    break
                }
                if (packet.length > MAX_DISCOVERY_DATAGRAM) continue
                val text = String(packet.data, packet.offset, packet.length, StandardCharsets.UTF_8)
                if (!text.contains(DISCOVERY_PROBE)) continue
                runCatching {
                    udp.send(DatagramPacket(reply, reply.size, packet.address, packet.port))
                }
            }
        }, "sg-peer-discover")
        thread.isDaemon = true
        thread.start()
        return udp
    }

    private fun handleConnection(
        client: Socket,
        repository: LibraryRepository,
        pairingToken: String,
        onStatus: (String) -> Unit,
    ) {
        client.soTimeout = SOCKET_TIMEOUT_MS
        val input = BufferedInputStream(client.inputStream)
        val headers = readHeaders(input) ?: run {
            writeJson(client, 400, JSONObject().put("error", "bad request"))
            return
        }
        val request = headers.first
        val fields = headers.second
        val presented = headerValue(fields, "authorization")
            ?.takeIf { it.startsWith("Bearer ", ignoreCase = true) }
            ?.substring(7)?.trim().orEmpty()
        if (pairingToken.isEmpty() || !constantTimeEquals(presented, pairingToken)) {
            writeJson(client, 401, JSONObject().put("error", "unauthorized"))
            return
        }

        val path = requestPath(request.target)
        when {
            request.method == "GET" && path == "/api/v1/ping" -> writeJson(
                client, 200,
                JSONObject().put("ok", true).put("app", DISCOVERY_APP).put("api_version", API_VERSION),
            )
            request.method == "GET" && path == "/api/v1/sync/state" -> writeJson(client, 200, syncState(repository))
            request.method == "GET" && path.startsWith("/api/v1/files/") -> handleFileGet(
                client, repository, path.substringAfter("/api/v1/files/"), headerValue(fields, "range"),
            )
            request.method == "POST" && path.startsWith("/api/v1/files/") -> handleFileUpload(
                client, repository, path.substringAfter("/api/v1/files/"), fields, onStatus,
            )
            request.method == "POST" && path == "/api/v1/sync/delta" -> handleDelta(client, repository, input, fields)
            else -> writeJson(client, 404, JSONObject().put("error", "not found"))
        }
    }

    private fun readHeaders(input: InputStream): Pair<PeerRequestLine, Map<String, String>>? {
        var remaining = MAX_HEADER_BYTES
        val first = readHeaderLine(input, remaining) ?: return null
        remaining -= first.toByteArray(StandardCharsets.ISO_8859_1).size + 2
        val request = parseRequestLine(first) ?: return null
        val fields = HashMap<String, String>(16)
        for (i in 0 until MAX_HEADER_LINES) {
            val line = readHeaderLine(input, remaining) ?: return null
            remaining -= line.toByteArray(StandardCharsets.ISO_8859_1).size + 2
            if (line.isEmpty()) return request to fields
            val colon = line.indexOf(':')
            if (colon > 0) {
                fields[line.substring(0, colon).trim().lowercase()] = line.substring(colon + 1).trim()
            }
        }
        return null
    }

    private fun readHeaderLine(input: InputStream, maxBytes: Int): String? {
        val out = ByteArrayOutputStream(128)
        while (true) {
            if (out.size() >= maxBytes) return null
            val b = input.read()
            if (b < 0) return null
            if (b == '\n'.code) break
            if (b != '\r'.code) out.write(b)
        }
        return String(out.toByteArray(), StandardCharsets.ISO_8859_1)
    }

    private fun readBody(
        statusOut: StatusOut,
        input: InputStream,
        fields: Map<String, String>,
        maxBytes: Long,
    ): ByteArray? {
        if (fields.containsKey("transfer-encoding")) {
            statusOut.status = 400
            return null
        }
        val length = fields["content-length"]?.toLongOrNull()?.takeIf { it >= 0 } ?: 0L
        if (length > maxBytes) {
            statusOut.status = 413
            return null
        }
        val out = ByteArrayOutputStream(length.toInt())
        val buffer = ByteArray(CHUNK_BYTES)
        var remaining = length
        while (remaining > 0) {
            val want = remaining.coerceAtMost(buffer.size.toLong()).toInt()
            val n = try {
                input.read(buffer, 0, want)
            } catch (_: IOException) {
                statusOut.status = 400
                return null
            }
            if (n < 0) {
                statusOut.status = 400
                return null
            }
            out.write(buffer, 0, n)
            remaining -= n
        }
        return out.toByteArray()
    }

    private class StatusOut(var status: Int = 200)

    private fun headerValue(fields: Map<String, String>, name: String): String? = fields[name.lowercase()]

    private fun handleFileGet(
        client: Socket,
        repository: LibraryRepository,
        id: String,
        rangeHeader: String?,
    ) {
        if (!isSafeTrackId(id)) {
            writeJson(client, 404, JSONObject().put("error", "track not found"))
            return
        }
        val prefs = prefsOf(repository)
        val file = synchronized(stateLock) { resolveTrackFile(repository, prefs, id) }
        if (file == null || !file.isFile || !isRegularFile(file)) {
            writeJson(client, 404, JSONObject().put("error", "file not found"))
            return
        }
        val total = file.length()
        val range = if (rangeHeader != null) {
            when (val parsed = parseRange(rangeHeader, total)) {
                is PeerRangeResult.Partial -> parsed
                PeerRangeResult.NotSatisfiable -> {
                    writeJson(
                        client, 416, JSONObject().put("error", "range not satisfiable"),
                        listOf("Content-Range" to "bytes */$total"),
                    )
                    return
                }
                PeerRangeResult.BadRequest -> {
                    writeJson(client, 400, JSONObject().put("error", "invalid range"))
                    return
                }
            }
        } else {
            null
        }
        writeFile(client, if (range != null) 206 else 200, file, range, total)
    }

    private fun handleFileUpload(
        client: Socket,
        repository: LibraryRepository,
        id: String,
        fields: Map<String, String>,
        onStatus: (String) -> Unit,
    ) {
        client.soTimeout = STREAM_TIMEOUT_MS
        if (!isSafeTrackId(id)) {
            writeJson(client, 400, JSONObject().put("error", "invalid track id"))
            return
        }
        if (fields.containsKey("transfer-encoding")) {
            writeJson(client, 400, JSONObject().put("error", "chunked upload unsupported"))
            return
        }
        val length = fields["content-length"]?.toLongOrNull()
        if (length == null || length < 0L) {
            writeJson(client, 411, JSONObject().put("error", "missing content length"))
            return
        }
        if (length > MAX_UPLOAD_BYTES) {
            writeJson(client, 413, JSONObject().put("error", "upload too large"))
            return
        }
        val ext = decodeHeaderValue(headerValue(fields, "x-sg-ext") ?: "mp3").lowercase()
        if (!isSafeExtension(ext)) {
            writeJson(client, 400, JSONObject().put("error", "invalid extension"))
            return
        }
        val musicDir = musicDir(repository)
        if (musicDir == null) {
            writeJson(client, 500, JSONObject().put("error", "music directory unavailable"))
            return
        }
        val dest = safeTrackFile(musicDir, id, ext)
        if (dest == null) {
            writeJson(client, 400, JSONObject().put("error", "unsafe destination path"))
            return
        }
        if (!musicDir.isDirectory && !musicDir.mkdirs()) {
            writeJson(client, 500, JSONObject().put("error", "cannot create music directory"))
            return
        }
        val tmp = File(musicDir, ".$id.$ext.upload")
        if (!isSafePath(tmp.absolutePath, musicDir)) {
            writeJson(client, 400, JSONObject().put("error", "unsafe temporary path"))
            return
        }
        val input = BufferedInputStream(client.inputStream, CHUNK_BYTES)
        val buffer = ByteArray(CHUNK_BYTES)
        var remaining = length
        var writeError: String? = null
        try {
            FileOutputStream(tmp).use { output ->
                while (remaining > 0L) {
                    val want = remaining.coerceAtMost(buffer.size.toLong()).toInt()
                    val n = try {
                        input.read(buffer, 0, want)
                    } catch (_: IOException) {
                        writeError = "incomplete upload"
                        break
                    }
                    if (n < 0) {
                        writeError = "incomplete upload"
                        break
                    }
                    output.write(buffer, 0, n)
                    remaining -= n
                }
                output.flush()
            }
        } catch (_: IOException) {
            writeError = "cannot write audio file"
        }
        if (writeError != null || remaining > 0L) {
            tmp.delete()
            writeJson(client, 400, JSONObject().put("error", writeError ?: "incomplete upload"))
            return
        }
        val prefs = prefsOf(repository)
        val track = synchronized(stateLock) {
            replaceRegularFile(tmp, dest)
            val old = overlayOf(prefs)[id]
            val local = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
                .firstOrNull { it.id == id }
            val metadata = uploadMetadata(fields, old, local, dest)
            val updated = old?.copy(
                path = dest.absolutePath,
                ext = ext,
                sizeBytes = dest.length(),
                mtimeMs = dest.lastModified(),
                title = metadata.title,
                artist = metadata.artist,
                album = metadata.album,
                genre = metadata.genre,
                year = metadata.year,
            ) ?: SyncedTrack(
                id = id, path = dest.absolutePath, ext = ext,
                title = metadata.title, artist = metadata.artist, album = metadata.album,
                genre = metadata.genre, year = metadata.year,
                durationMs = local?.durationMs ?: 0L,
                rating = local?.rating ?: 0, playCount = local?.playCount ?: 0,
                sizeBytes = dest.length(), mtimeMs = dest.lastModified(),
            )
            if (prefs != null) {
                val overlay = overlayOf(prefs).toMutableMap()
                overlay[id] = updated
                saveOverlay(prefs, overlay)
            }
            scanAudio(contextOf(repository), dest, updated.toJson())
            updated.toTrackJson()
        }
        status(onStatus, "Received ${dest.name} (${dest.length()} bytes)")
        writeJson(client, 200, JSONObject().put("ok", true).put("track", track))
    }

    private fun handleDelta(
        client: Socket,
        repository: LibraryRepository,
        input: InputStream,
        fields: Map<String, String>,
    ) {
        val statusOut = StatusOut()
        val body = readBody(statusOut, input, fields, MAX_JSON_BYTES.toLong())
        if (body == null) {
            val error = if (statusOut.status == 413) "payload too large" else "bad request body"
            writeJson(client, statusOut.status, JSONObject().put("error", error))
            return
        }
        val root = runCatching { JSONObject(String(body, StandardCharsets.UTF_8)) }.getOrNull()
        if (root == null) {
            writeJson(client, 400, JSONObject().put("error", "bad JSON"))
            return
        }
        val result = synchronized(stateLock) { applyDelta(repository, root) }
        if (result.status != 200) {
            writeJson(client, result.status, JSONObject().put("error", result.error))
            return
        }
        writeJson(client, 200, JSONObject()
            .put("ok", true)
            .put("library_revision", result.libraryRevision)
            .put("playlist_revision", result.playlistRevision)
            .put("conflicts", result.conflicts)
            .put("state", syncState(repository)),
        )
    }

    private class DeltaResult(
        val status: Int,
        val error: String = "",
        val libraryRevision: Long = 0L,
        val playlistRevision: Long = 0L,
        val conflicts: Int = 0,
    )

    private fun applyDelta(repository: LibraryRepository, root: JSONObject): DeltaResult {
        val prefs = prefsOf(repository)
        val now = nowMs()
        val defaultTs = root.optLong("modified_ms", 0L).takeIf { it > 0L } ?: now
        val timestamps = readTimestamps(prefs).toMutableMap()
        val overlay = overlayOf(prefs).toMutableMap()
        val localTracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
        val knownIds = localTracks.map { it.id }.toSet() + overlay.keys
        var conflicts = 0
        var error: String? = null

        val ratings = jsonObjects(root.optJSONArray("ratings"))
        for (item in ratings) {
            val id = item.optString("track_id")
            if (!isSafeTrackId(id) || id !in knownIds) continue
            val key = "rating:$id"
            val incoming = item.optLong("modified_ms", defaultTs)
            if (!shouldApplyTimestamp(incoming, timestamps[key] ?: 0L)) {
                conflicts++
                continue
            }
            val rating = item.optInt("rating").coerceIn(0, 5)
            repository.setRating(id, rating)
            overlay[id]?.let { overlay[id] = it.copy(rating = rating) }
            timestamps[key] = incoming
        }

        val playCounts = jsonObjects(root.optJSONArray("play_counts"))
        for (item in playCounts) {
            val id = item.optString("track_id")
            if (!isSafeTrackId(id) || id !in knownIds) continue
            val key = "play_count:$id"
            val incoming = item.optLong("modified_ms", defaultTs)
            if (!shouldApplyTimestamp(incoming, timestamps[key] ?: 0L)) {
                conflicts++
                continue
            }
            val delta = item.optLong("delta", 0L).coerceAtLeast(0L)
            if (prefs != null) {
                val next = (repository.playCountOf(id).toLong() + delta).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                prefs.edit().putInt("plays:$id", next).apply()
            }
            overlay[id]?.let { entry ->
                val next = (entry.playCount.toLong() + delta).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
                overlay[id] = entry.copy(playCount = next)
            }
            timestamps[key] = incoming
        }

        val upserts = jsonObjects(root.optJSONArray("playlists_upsert"))
        val playlistObjs = ArrayList<Pair<String, JSONObject>>(upserts.size)
        for (item in upserts) {
            val sgpl = runCatching { SgplCodec.fromJson(item.toString()) }.getOrNull()
            if (sgpl == null) {
                error = "invalid playlist upsert"
                break
            }
            val id = item.optString("id").ifBlank { sgpl.name }
            if (!isSafeTrackId(id)) {
                error = "invalid playlist id"
                break
            }
            playlistObjs += id to item
        }
        if (error != null) return DeltaResult(400, error!!)

        val playlists = repository.playlists().toMutableList()
        for ((id, item) in playlistObjs) {
            val key = "playlist:$id"
            val incoming = item.optLong("modified_ms", 0L).takeIf { it > 0L } ?: defaultTs
            if (!shouldApplyTimestamp(incoming, timestamps[key] ?: 0L)) {
                conflicts++
                continue
            }
            val sgpl = SgplCodec.fromJson(item.toString())
            val merged = Playlist(
                id = id,
                name = sgpl.name.ifBlank { "Untitled" },
                trackIds = sgpl.entries.map { it.trackId }.filter(::isSafeTrackId),
                auto = sgpl.rules != null || item.optBoolean("auto"),
            )
            val index = playlists.indexOfFirst { it.id == merged.id || it.name == merged.name }
            if (index >= 0) playlists[index] = merged else playlists += merged
            writePlaylistFile(contextOf(repository), id, item)
            timestamps[key] = incoming
        }

        val deletes = jsonArray(root.optJSONArray("playlists_delete"))
        for (i in 0 until deletes.length()) {
            val id = deletes.optString(i)
            if (!isSafeTrackId(id)) return DeltaResult(400, "invalid playlist delete")
            val key = "playlist:$id"
            if (!shouldApplyTimestamp(defaultTs, timestamps[key] ?: 0L)) {
                conflicts++
                continue
            }
            if (playlists.any { it.id == id }) {
                playlists.removeAll { it.id == id }
                deletePlaylistFile(contextOf(repository), id)
                timestamps.remove(key)
            }
        }
        repository.savePlaylists(playlists)

        val stations = repository.radioStations().toMutableList()
        val stationUpserts = jsonObjects(root.optJSONArray("stations_upsert"))
        for (item in stationUpserts) {
            val name = item.optString("name").trim()
            val url = item.optString("url").trim()
            if (name.isEmpty() || !url.startsWith("http")) {
                error = "invalid station"
                break
            }
            val id = item.optString("id").ifBlank { stableId(url) }
            val key = "station:$id"
            if (!shouldApplyTimestamp(defaultTs, timestamps[key] ?: 0L)) {
                conflicts++
                continue
            }
            val station = RadioStation(
                id = id,
                name = name,
                url = url,
                genre = item.optString("genre"),
                country = item.optString("country"),
                bitrate = item.optInt("bitrate"),
            )
            val index = stations.indexOfFirst { it.id == station.id }
            if (index >= 0) stations[index] = station else stations += station
            timestamps[key] = defaultTs
        }
        if (error != null) return DeltaResult(400, error!!)
        repository.saveRadioStations(stations)

        if (prefs != null) {
            saveTimestamps(prefs, timestamps)
            saveOverlay(prefs, overlay)
        }
        val libraryRevision = prefs?.getLong(PREFS_LIBRARY_REVISION, 0L) ?: 0L
        val playlistRevision = prefs?.getLong(PREFS_PLAYLIST_REVISION, 0L) ?: 0L
        val nextLibrary = libraryRevision + 1L
        val nextPlaylist = playlistRevision + 1L
        prefs?.edit()
            ?.putLong(PREFS_LIBRARY_REVISION, nextLibrary)
            ?.putLong(PREFS_PLAYLIST_REVISION, nextPlaylist)
            ?.apply()
        return DeltaResult(200, "", nextLibrary, nextPlaylist, conflicts)
    }

    private fun runSync(
        baseUrl: String,
        token: String,
        repository: LibraryRepository,
        onStatus: (String) -> Unit,
    ): PeerSyncSummary {
        val prefs = prefsOf(repository)
        val context = contextOf(repository)
        val musicDir = musicDir(repository)
            ?: throw IOException("App external music directory unavailable")
        if (!musicDir.isDirectory && !musicDir.mkdirs()) {
            throw IOException("Cannot create music directory: ${musicDir.path}")
        }

        onStatus("Fetching sync state…")
        val state = requestJson(openConnection(baseUrl, "GET", "/sync/state", token, SOCKET_TIMEOUT_MS))
        if (state.optInt("api_version", -1) != API_VERSION) {
            throw IOException("Unsupported peer Sync API version ${state.optInt("api_version", -1)}")
        }
        val peerDevice = state.optString("device").ifBlank { "peer" }
        val stateTs = state.optLong("server_time_ms", 0L).takeIf { it > 0L } ?: nowMs()
        var summary = PeerSyncSummary(peerDevice = peerDevice)
        val errors = mutableListOf<String>()
        val timestamps = readTimestamps(prefs).toMutableMap()
        val overlay = overlayOf(prefs).toMutableMap()
        val downloadedIds = HashSet<String>()
        val expectedNames = HashSet<String>()

        val peerFileEntries = jsonObjects(state.optJSONArray("files"))
        val peerTracks = HashMap<String, JSONObject>()
        jsonObjects(state.optJSONArray("tracks")).forEach { track ->
            val id = track.optString("id")
            if (isSafeTrackId(id)) peerTracks[id] = track
        }
        for (entry in peerFileEntries) {
            val id = entry.optString("track_id")
            if (!isSafeTrackId(id) || !entry.optBoolean("available")) continue
            val ext = extensionOf(peerTracks[id]?.optString("path").orEmpty())
            val name = "$id.$ext"
            expectedNames += name
            val dest = safeTrackFile(musicDir, id, ext) ?: continue
            val existing = overlay[id]
            val sizeBytes = entry.optLong("size_bytes", 0L)
            val mtimeMs = entry.optLong("mtime_ms", 0L)
            val needsDownload = !dest.isFile || !isRegularFile(dest) ||
                (sizeBytes > 0L && dest.length() != sizeBytes) ||
                (mtimeMs > 0L && dest.lastModified() != mtimeMs)
            if (!needsDownload) {
                downloadedIds += id
                continue
            }
            val trackMeta = peerTracks[id]
            onStatus("Downloading ${trackMeta?.optString("title").ifNullOrBlank(id)}…")
            try {
                val bytesAdded = downloadTrack(
                    baseUrl, token, id, dest, trackMeta, context, sizeBytes,
                )
                summary.filesReceived++
                summary.bytesReceived += bytesAdded
                downloadedIds += id
                if (prefs != null) {
                    overlay[id] = SyncedTrack(
                        id = id, path = dest.absolutePath, ext = ext,
                        title = trackMeta?.optString("title").orEmpty(),
                        artist = trackMeta?.optString("artist").orEmpty(),
                        album = trackMeta?.optString("album").orEmpty(),
                        genre = trackMeta?.optString("genre").orEmpty(),
                        year = trackMeta?.optInt("year") ?: 0,
                        durationMs = trackMeta?.optLong("duration_ms") ?: 0L,
                        rating = trackMeta?.optInt("rating") ?: 0,
                        playCount = trackMeta?.optInt("play_count") ?: 0,
                        sizeBytes = dest.length(), mtimeMs = dest.lastModified(),
                    )
                }
            } catch (e: Exception) {
                errors += "Download $id: ${e.message ?: "failed"}"
            }
        }

        val localTracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
        val knownIds = localTracks.map { it.id }.toSet() + overlay.keys
        for ((id, track) in peerTracks) {
            val rating = track.optInt("rating")
            if (rating <= 0 || id !in knownIds) continue
            val key = "rating:$id"
            if (shouldApplyTimestamp(stateTs, timestamps[key] ?: 0L)) {
                repository.setRating(id, rating)
                timestamps[key] = stateTs
                summary.ratingsReceived++
            } else {
                summary.conflicts++
            }
        }

        val playlists = repository.playlists().toMutableList()
        jsonObjects(state.optJSONArray("playlists")).forEach { item ->
            val sgpl = runCatching { SgplCodec.fromJson(item.toString()) }.getOrNull() ?: return@forEach
            val id = item.optString("id").ifBlank { sgpl.name }
            if (!isSafeTrackId(id)) return@forEach
            val key = "playlist:$id"
            val incoming = item.optLong("modified_ms", 0L).takeIf { it > 0L } ?: stateTs
            if (!shouldApplyTimestamp(incoming, timestamps[key] ?: 0L)) {
                summary.conflicts++
                return@forEach
            }
            val merged = Playlist(
                id = id,
                name = sgpl.name.ifBlank { "Untitled" },
                trackIds = sgpl.entries.map { it.trackId }.filter(::isSafeTrackId),
                auto = sgpl.rules != null || item.optBoolean("auto"),
            )
            val index = playlists.indexOfFirst { it.id == merged.id || it.name == merged.name }
            if (index >= 0) playlists[index] = merged else playlists += merged
            writePlaylistFile(context, id, item)
            timestamps[key] = incoming
            summary.playlistsReceived++
        }
        repository.savePlaylists(playlists)

        val stations = repository.radioStations().toMutableList()
        jsonObjects(state.optJSONArray("radio")).forEach { item ->
            val name = item.optString("name").trim()
            val url = item.optString("url").trim()
            if (name.isEmpty() || !url.startsWith("http")) return@forEach
            val id = item.optString("id").ifBlank { stableId(url) }
            val key = "station:$id"
            if (!shouldApplyTimestamp(stateTs, timestamps[key] ?: 0L)) {
                summary.conflicts++
                return@forEach
            }
            val station = RadioStation(
                id = id, name = name, url = url,
                genre = item.optString("genre"), country = item.optString("country"),
                bitrate = item.optInt("bitrate"),
            )
            val index = stations.indexOfFirst { it.id == station.id }
            if (index >= 0) stations[index] = station else stations += station
            timestamps[key] = stateTs
            summary.stationsReceived++
        }
        repository.saveRadioStations(stations)
        if (prefs != null) {
            saveTimestamps(prefs, timestamps)
            saveOverlay(prefs, overlay)
        }

        onStatus("Pushing local delta…")
        val deltaResult = pushDelta(baseUrl, token, repository, timestamps, prefs, summary)
        if (deltaResult.hasError != null) errors += deltaResult.hasError

        onStatus("Checking local recordings…")
        val uploaded = readLongMap(prefs, PREFS_UPLOADED_FILES).toMutableMap()
        for (file in musicDir.listFiles().orEmpty()) {
            if (!file.isFile || !isRegularFile(file)) continue
            val name = file.name
            val ext = file.extension.lowercase()
            val stem = file.name.substringBeforeLast('.', name)
            if (name in expectedNames || ext !in audioExtensions ||
                file.length() <= 0L || file.length() > MAX_UPLOAD_BYTES ||
                !isSafeTrackId(stem)
            ) continue
            val mtime = file.lastModified()
            if (uploaded[name] == mtime) continue
            onStatus("Uploading $name…")
            try {
                uploadTrack(baseUrl, token, stem, ext, file)
                uploaded[name] = mtime
                summary.filesSent++
                summary.bytesSent += file.length()
            } catch (e: Exception) {
                errors += "Upload $name: ${e.message ?: "failed"}"
            }
        }
        if (prefs != null) saveLongMap(prefs, PREFS_UPLOADED_FILES, uploaded)
        summary.errors.addAll(errors)
        onStatus(
            "Wi-Fi peer sync complete: ${summary.filesReceived} files received, " +
                "${summary.filesSent} files sent, ${summary.conflicts} conflicts",
        )
        return summary
    }

    private class PushResult(val hasError: String? = null)

    private fun pushDelta(
        baseUrl: String,
        token: String,
        repository: LibraryRepository,
        timestamps: Map<String, Long>,
        prefs: SharedPreferences?,
        summary: PeerSyncSummary,
    ): PushResult {
        val now = nowMs()
        val localTracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
        val overlay = overlayOf(prefs)
        val allTracks = (localTracks.map { it.id } + overlay.keys).distinct()
        val ratings = JSONArray()
        for (id in allTracks.take(MAX_DELTA_ITEMS)) {
            if (!isSafeTrackId(id)) continue
            val rating = repository.ratingOf(id).takeIf { it > 0 } ?: overlay[id]?.rating ?: 0
            if (rating <= 0) continue
            ratings.put(JSONObject()
                .put("track_id", id)
                .put("rating", rating.coerceIn(0, 5))
                .put("modified_ms", timestamps["rating:$id"] ?: now))
        }
        val pushedPlays = readIntMap(prefs, PREFS_PUSHED_PLAYS)
        val playCounts = JSONArray()
        for (track in localTracks.take(MAX_DELTA_ITEMS)) {
            if (!isSafeTrackId(track.id)) continue
            val delta = track.playCount - (pushedPlays[track.id] ?: 0)
            if (delta <= 0) continue
            playCounts.put(JSONObject()
                .put("track_id", track.id)
                .put("delta", delta)
                .put("modified_ms", timestamps["play_count:${track.id}"] ?: now))
        }
        val currentPlaylists = repository.playlists()
        val playlistsUpsert = JSONArray()
        for (playlist in currentPlaylists.take(MAX_DELTA_ITEMS)) {
            val id = playlist.id.ifBlank { stableId(playlist.name) }
            if (!isSafeTrackId(id)) continue
            val revision = timestamps["playlist:$id"] ?: now
            val sgplText = readPlaylistFile(contextOf(repository), id)
            val obj = if (sgplText != null) {
                val parsed = runCatching { JSONObject(sgplText) }.getOrNull()
                if (parsed != null && parsed.optString("name") == playlist.name) parsed
                else buildSgplJson(playlist, localTracks, id, revision)
            } else {
                buildSgplJson(playlist, localTracks, id, revision)
            }
            obj.put("id", id)
                .put("name", playlist.name)
                .put("created_ms", timestamps["playlist:$id"] ?: revision)
                .put("modified_ms", revision)
                .put("auto", playlist.auto)
            playlistsUpsert.put(obj)
        }
        val knownPlaylists = readStringList(prefs, PREFS_KNOWN_PLAYLISTS).toSet()
        val playlistsDelete = JSONArray()
        if (knownPlaylists.isNotEmpty()) {
            val currentIds = currentPlaylists.map { it.id }.toSet()
            (knownPlaylists - currentIds).filter(::isSafeTrackId).forEach { playlistsDelete.put(it) }
        }
        val stationsUpsert = JSONArray()
        repository.radioStations().take(MAX_DELTA_ITEMS).forEach { s ->
            stationsUpsert.put(JSONObject()
                .put("id", s.id)
                .put("name", s.name)
                .put("url", s.url)
                .put("genre", s.genre)
                .put("country", s.country)
                .put("bitrate", s.bitrate))
        }
        val delta = JSONObject()
            .put("device_id", localDeviceName())
            .put("base_library_revision", prefs?.getLong(PREFS_LIBRARY_REVISION, 0L) ?: 0L)
            .put("base_playlist_revision", prefs?.getLong(PREFS_PLAYLIST_REVISION, 0L) ?: 0L)
            .put("modified_ms", now)
            .put("ratings", ratings)
            .put("play_counts", playCounts)
            .put("playlists_upsert", playlistsUpsert)
            .put("playlists_delete", playlistsDelete)
            .put("stations_upsert", stationsUpsert)
        val response = postJson(baseUrl, token, "/sync/delta", delta)
        summary.conflicts += response.optInt("conflicts")
        if (prefs != null) {
            val editor = prefs.edit()
                .putLong(PREFS_LIBRARY_REVISION, response.optLong("library_revision", 0L))
                .putLong(PREFS_PLAYLIST_REVISION, response.optLong("playlist_revision", 0L))
            localTracks.forEach { track ->
                if ((pushedPlays[track.id] ?: 0) != track.playCount) {
                    editor.putInt("pushed_plays:${track.id}", track.playCount)
                }
            }
            val known = JSONArray()
            currentPlaylists.map { it.id }.forEach { known.put(it) }
            editor.putString(PREFS_KNOWN_PLAYLISTS, known.toString()).apply()
        }
        return PushResult()
    }

    private fun downloadTrack(
        baseUrl: String,
        token: String,
        id: String,
        dest: File,
        meta: JSONObject?,
        context: Context?,
        expectedSize: Long,
    ): Long {
        var resumeAt = if (dest.isFile) dest.length() else 0L
        if (resumeAt >= MAX_TRACK_BYTES) {
            throw IOException("Track $id exceeds $MAX_TRACK_BYTES bytes")
        }
        var added = 0L
        for (attempt in 0 until 2) {
            val conn = openConnection(baseUrl, "GET", "/files/$id", token, STREAM_TIMEOUT_MS)
            try {
                if (resumeAt > 0L) conn.setRequestProperty("Range", "bytes=$resumeAt-")
                val code = conn.responseCode
                if (code == 416) {
                    if (!dest.delete()) throw IOException("Cannot restart download of $dest")
                    resumeAt = 0L
                    continue
                }
                if (code != 200 && code != 206) {
                    throw IOException("Download HTTP $code")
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
                if (total > MAX_TRACK_BYTES || start + contentLength.coerceAtLeast(0L) > MAX_TRACK_BYTES) {
                    throw IOException("Track $id exceeds $MAX_TRACK_BYTES bytes")
                }
                if (!append && dest.isFile && !dest.delete()) {
                    throw IOException("Cannot replace $dest")
                }
                dest.parentFile?.mkdirs()
                var written = start
                conn.inputStream.use { input ->
                    FileOutputStream(dest, append).use { output ->
                        val buffer = ByteArray(CHUNK_BYTES)
                        while (true) {
                            val room = (MAX_TRACK_BYTES - written + 1L).coerceAtMost(buffer.size.toLong()).toInt()
                            val n = input.read(buffer, 0, room)
                            if (n < 0) break
                            if (written + n > MAX_TRACK_BYTES) {
                                throw IOException("Track $id exceeds $MAX_TRACK_BYTES bytes")
                            }
                            output.write(buffer, 0, n)
                            written += n
                        }
                        output.flush()
                    }
                }
                if (expectedSize > 0L && dest.length() != expectedSize) {
                    throw IOException("Downloaded size mismatch for $id")
                }
                added = written - start
                scanAudio(context, dest, meta)
                return added
            } finally {
                conn.disconnect()
            }
        }
        throw IOException("Download failed for track $id")
    }

    private fun uploadTrack(
        baseUrl: String,
        token: String,
        id: String,
        ext: String,
        file: File,
    ) {
        val conn = openConnection(baseUrl, "POST", "/files/$id", token, STREAM_TIMEOUT_MS)
        conn.doOutput = true
        conn.setFixedLengthStreamingMode(file.length())
        conn.setRequestProperty("Content-Type", "application/octet-stream")
        val title = file.name.substringBeforeLast('.', file.name)
        conn.setRequestProperty("X-SG-Ext", encodeHeaderValue(ext))
        conn.setRequestProperty("X-SG-Title", encodeHeaderValue(title))
        try {
            FileInputStream(file).use { input ->
                conn.outputStream.use { output -> input.copyTo(output, CHUNK_BYTES) }
            }
            val code = conn.responseCode
            val text = readResponseText(conn, MAX_JSON_BYTES)
            if (code !in 200..299) throw IOException("Upload HTTP $code: ${text.take(160)}")
        } finally {
            conn.disconnect()
        }
    }

    private fun requestJson(conn: HttpURLConnection): JSONObject {
        try {
            val code = conn.responseCode
            val text = readResponseText(conn, MAX_JSON_BYTES)
            if (code !in 200..299) throw IOException("Sync HTTP $code: ${text.take(160)}")
            return JSONObject(text.ifBlank { "{}" })
        } finally {
            conn.disconnect()
        }
    }

    private fun postJson(baseUrl: String, token: String, path: String, body: JSONObject): JSONObject {
        val conn = openConnection(baseUrl, "POST", path, token, SOCKET_TIMEOUT_MS)
        conn.doOutput = true
        conn.setRequestProperty("Content-Type", "application/json")
        try {
            val bytes = body.toString().toByteArray(StandardCharsets.UTF_8)
            if (bytes.size > MAX_JSON_BYTES) throw IOException("Delta exceeds $MAX_JSON_BYTES bytes")
            conn.outputStream.use { it.write(bytes) }
            return requestJson(conn)
        } catch (e: Exception) {
            conn.disconnect()
            throw e
        }
    }

    private fun openConnection(
        baseUrl: String,
        method: String,
        path: String,
        token: String,
        timeoutMs: Int,
    ): HttpURLConnection {
        val conn = URL(baseUrl + path).openConnection() as HttpURLConnection
        conn.connectTimeout = CONNECT_TIMEOUT_MS
        conn.readTimeout = timeoutMs
        conn.requestMethod = method
        conn.setRequestProperty("Authorization", "Bearer $token")
        conn.setRequestProperty("Connection", "close")
        return conn
    }

    private fun readResponseText(conn: HttpURLConnection, maxBytes: Int): String {
        val stream = try {
            if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
        } catch (_: IOException) {
            conn.errorStream
        } ?: return ""
        return stream.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(CHUNK_BYTES)
            while (out.size() < maxBytes) {
                val n = input.read(buffer, 0, (maxBytes - out.size()).coerceAtMost(buffer.size))
                if (n < 0) break
                out.write(buffer, 0, n)
            }
            String(out.toByteArray(), StandardCharsets.UTF_8)
        }
    }

    private fun writeJson(client: Socket, status: Int, body: JSONObject, extra: List<Pair<String, String>> = emptyList()) {
        val text = body.toString()
        val contentLength = text.toByteArray(StandardCharsets.UTF_8).size
        val head = buildString {
            append("HTTP/1.1 $status ${reason(status)}\r\n")
            append("Content-Type: application/json; charset=utf-8\r\n")
            append("Content-Length: $contentLength\r\n")
            extra.forEach { (k, v) -> append("$k: $v\r\n") }
            append("Connection: close\r\n\r\n")
        }
        try {
            client.soTimeout = STREAM_TIMEOUT_MS
            client.outputStream.use { out ->
                out.write(head.toByteArray(StandardCharsets.US_ASCII))
                out.write(text.toByteArray(StandardCharsets.UTF_8))
                out.flush()
            }
        } catch (_: IOException) {
        }
    }

    private fun writeFile(client: Socket, status: Int, file: File, range: PeerRangeResult.Partial?, total: Long) {
        val start = range?.start ?: 0L
        val length = if (range != null) range.end - range.start + 1L else total
        val head = buildString {
            append("HTTP/1.1 $status ${reason(status)}\r\n")
            append("Content-Type: ${contentTypeFor(file)}\r\n")
            append("Accept-Ranges: bytes\r\n")
            append("Content-Length: $length\r\n")
            if (range != null) append("Content-Range: bytes ${range.start}-${range.end}/$total\r\n")
            append("Connection: close\r\n\r\n")
        }
        try {
            client.soTimeout = STREAM_TIMEOUT_MS
            FileInputStream(file).use { input ->
                if (start > 0L && input.skip(start) != start) return
                client.outputStream.use { output ->
                    output.write(head.toByteArray(StandardCharsets.US_ASCII))
                    val buffer = ByteArray(CHUNK_BYTES)
                    var remaining = length
                    while (remaining > 0L) {
                        val want = remaining.coerceAtMost(buffer.size.toLong()).toInt()
                        val n = input.read(buffer, 0, want)
                        if (n < 0) break
                        output.write(buffer, 0, n)
                        remaining -= n
                    }
                    output.flush()
                }
            }
        } catch (_: IOException) {
        }
    }

    private fun syncState(repository: LibraryRepository): JSONObject {
        val prefs = prefsOf(repository)
        val overlay = overlayOf(prefs)
        val musicDir = musicDir(repository)
        val tracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
        val timestamps = readTimestamps(prefs)
        val trackMap = LinkedHashMap<String, JSONObject>()
        val fileArray = JSONArray()

        for (track in tracks) {
            val file = resolveLocalTrackFile(track, musicDir, overlay[track.id])
            val available = file != null && isRegularFile(file)
            val path = file?.absolutePath ?: track.path
            trackMap[track.id] = JSONObject()
                .put("id", track.id)
                .put("title", track.title)
                .put("artist", track.artist)
                .put("album", track.album)
                .put("genre", track.genre)
                .put("year", track.year)
                .put("duration_ms", track.durationMs)
                .put("rating", track.rating)
                .put("play_count", track.playCount)
                .put("path", path)
                .put("uri", track.uri)
            fileArray.put(JSONObject()
                .put("track_id", track.id)
                .put("size_bytes", if (available) file!!.length() else 0L)
                .put("mtime_ms", if (available) file!!.lastModified() else 0L)
                .put("available", available))
        }
        for ((id, entry) in overlay) {
            if (!isSafeTrackId(id) || id in trackMap) continue
            val file = resolveOverlayFile(entry, musicDir)
            val available = file != null && isRegularFile(file)
            trackMap[id] = entry.toTrackJson()
            fileArray.put(JSONObject()
                .put("track_id", id)
                .put("size_bytes", if (available) file!!.length() else entry.sizeBytes)
                .put("mtime_ms", if (available) file!!.lastModified() else entry.mtimeMs)
                .put("available", available))
        }

        val trackArray = JSONArray()
        trackMap.values.forEach { trackArray.put(it) }
        val now = nowMs()
        val playlists = JSONArray()
        for (playlist in repository.playlists()) {
            val key = "playlist:${playlist.id}"
            val revision = timestamps[key] ?: now.also {
                if (prefs != null) {
                    val updated = timestamps.toMutableMap()
                    updated[key] = it
                    saveTimestamps(prefs, updated)
                }
            }
            val sgpl = SgplCodec.fromTracks(
                playlist.name,
                tracks.filter { it.id in playlist.trackIds },
            )
            val obj = JSONObject(SgplCodec.toJson(sgpl))
                .put("format", SGPL_WIRE_FORMAT)
                .put("version", SgplCodec.VERSION)
                .put("id", playlist.id)
                .put("created_ms", revision)
                .put("modified_ms", revision)
                .put("auto", playlist.auto)
                .put("metadata", JSONObject().put("source", "android"))
            playlists.put(obj)
        }
        val radio = JSONArray()
        repository.radioStations().forEach { s ->
            radio.put(JSONObject()
                .put("id", s.id)
                .put("name", s.name)
                .put("url", s.url)
                .put("genre", s.genre)
                .put("country", s.country)
                .put("bitrate", s.bitrate))
        }
        val favorites = JSONArray()
        repository.radioFavorites().sorted().forEach { favorites.put(it) }
        return JSONObject()
            .put("api_version", API_VERSION)
            .put("device", localDeviceName())
            .put("server_time_ms", now)
            .put("library_revision", prefs?.getLong(PREFS_LIBRARY_REVISION, 0L) ?: 0L)
            .put("playlist_revision", prefs?.getLong(PREFS_PLAYLIST_REVISION, 0L) ?: 0L)
            .put("tracks", trackArray)
            .put("playlists", playlists)
            .put("radio", radio)
            .put("radio_favorites", favorites)
            .put("skins", JSONArray())
            .put("files", fileArray)
    }

    private fun resolveTrackFile(repository: LibraryRepository, prefs: SharedPreferences?, id: String): File? {
        val musicDir = musicDir(repository)
        overlayOf(prefs)[id]?.let { entry ->
            val file = resolveOverlayFile(entry, musicDir)
            if (file != null) return file
        }
        runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
            .firstOrNull { it.id == id }?.let { track ->
                val file = resolveLocalTrackFile(track, musicDir, null)
                if (file != null) return file
            }
        return musicDir?.let { dir ->
            audioExtensions.firstNotNullOfOrNull { ext -> safeTrackFile(dir, id, ext)?.takeIf(::isRegularFile) }
        }
    }

    private fun resolveOverlayFile(entry: SyncedTrack, musicDir: File?): File? {
        val ext = entry.ext.ifBlank { extensionOf(entry.path) }
        if (musicDir != null) {
            val confined = safeTrackFile(musicDir, entry.id, ext)
            if (confined != null && isRegularFile(confined) && confined.absolutePath == entry.path) {
                return confined
            }
            val byName = File(musicDir, File(entry.path).name)
            if (byName.name == "${entry.id}.$ext" && isSafePath(byName.absolutePath, musicDir) &&
                isRegularFile(byName)
            ) {
                return byName
            }
        }
        val raw = File(entry.path)
        if (raw.name != "${entry.id}.$ext" || !isSafePath(entry.path, raw.parentFile ?: raw)) return null
        return raw.takeIf(::isRegularFile)
    }

    private fun resolveLocalTrackFile(track: Track, musicDir: File?, overlay: SyncedTrack?): File? {
        if (overlay != null) {
            val file = resolveOverlayFile(overlay, musicDir)
            if (file != null) return file
        }
        val path = track.path
        if (path.isNotBlank() && !path.startsWith("content://")) {
            val file = File(path)
            val root = try {
                Environment.getExternalStorageDirectory()
            } catch (_: Exception) {
                file.parentFile ?: file
            }
            if (isSafePath(path, root) && isRegularFile(file)) return file
        }
        val ext = extensionOf(path)
        return musicDir?.let { safeTrackFile(it, track.id, ext) }?.takeIf(::isRegularFile)
    }

    private fun isRegularFile(file: File): Boolean = try {
        file.isFile && !Files.isSymbolicLink(file.toPath())
    } catch (_: Exception) {
        false
    }

    private fun replaceRegularFile(tmp: File, dest: File) {
        if (dest.exists()) {
            if (!isRegularFile(dest) || !dest.delete()) throw IOException("Cannot replace ${dest.name}")
        }
        if (!tmp.renameTo(dest)) throw IOException("Cannot write ${dest.name}")
    }

    private fun uploadMetadata(
        fields: Map<String, String>,
        previous: SyncedTrack?,
        local: Track?,
        dest: File,
    ): UploadMeta {
        fun field(name: String): String = decodeHeaderValue(headerValue(fields, "x-sg-$name") ?: "").trim()
        val year = field("year").filter(::isDigit).take(4).toIntOrNull() ?: 0
        return UploadMeta(
            title = field("title").ifBlank { previous?.title.orEmpty() }
                .ifBlank { local?.title.orEmpty() }
                .ifBlank { dest.name.substringBeforeLast('.', dest.name) },
            artist = field("artist").ifBlank { previous?.artist.orEmpty() }.ifBlank { local?.artist.orEmpty() },
            album = field("album").ifBlank { previous?.album.orEmpty() }.ifBlank { local?.album.orEmpty() },
            genre = field("genre").ifBlank { previous?.genre.orEmpty() }.ifBlank { local?.genre.orEmpty() },
            year = year.takeIf { it > 0 } ?: previous?.year ?: local?.year ?: 0,
        )
    }

    private data class UploadMeta(
        val title: String, val artist: String, val album: String, val genre: String, val year: Int,
    )

    private data class SyncedTrack(
        val id: String,
        val path: String,
        val ext: String,
        val title: String,
        val artist: String,
        val album: String,
        val genre: String,
        val year: Int,
        val durationMs: Long,
        val rating: Int,
        val playCount: Int,
        val sizeBytes: Long,
        val mtimeMs: Long,
    ) {
        fun toJson(): JSONObject = JSONObject()
            .put("id", id)
            .put("path", path)
            .put("ext", ext)
            .put("title", title)
            .put("artist", artist)
            .put("album", album)
            .put("genre", genre)
            .put("year", year)
            .put("duration_ms", durationMs)
            .put("rating", rating)
            .put("play_count", playCount)
            .put("size_bytes", sizeBytes)
            .put("mtime_ms", mtimeMs)

        fun toTrackJson(): JSONObject = JSONObject()
            .put("id", id)
            .put("title", title)
            .put("artist", artist)
            .put("album", album)
            .put("genre", genre)
            .put("year", year)
            .put("duration_ms", durationMs)
            .put("rating", rating)
            .put("play_count", playCount)
            .put("path", path)
            .put("uri", path)

        companion object {
            fun fromJson(obj: JSONObject): SyncedTrack? {
                val id = obj.optString("id")
                val path = obj.optString("path")
                if (!isSafeTrackId(id) || path.isBlank()) return null
                return SyncedTrack(
                    id = id,
                    path = path,
                    ext = obj.optString("ext").ifBlank { extensionOf(path) },
                    title = obj.optString("title"),
                    artist = obj.optString("artist"),
                    album = obj.optString("album"),
                    genre = obj.optString("genre"),
                    year = obj.optInt("year"),
                    durationMs = obj.optLong("duration_ms"),
                    rating = obj.optInt("rating"),
                    playCount = obj.optInt("play_count"),
                    sizeBytes = obj.optLong("size_bytes"),
                    mtimeMs = obj.optLong("mtime_ms"),
                )
            }
        }
    }

    private fun buildSgplJson(playlist: Playlist, tracks: List<Track>, id: String, revision: Long): JSONObject {
        val byId = tracks.associateBy { it.id }
        val sgpl = SgplCodec.fromTracks(playlist.name, playlist.trackIds.mapNotNull { byId[it] })
        return JSONObject(SgplCodec.toJson(sgpl))
            .put("format", SgplCodec.FORMAT)
            .put("version", SgplCodec.VERSION)
            .put("id", id)
            .put("created_ms", revision)
            .put("modified_ms", revision)
            .put("auto", playlist.auto)
    }

    private fun writePlaylistFile(context: Context?, id: String, json: JSONObject) {
        val dir = File(context?.filesDir ?: return, "playlists")
        if (!dir.isDirectory && !dir.mkdirs()) return
        val file = safeTrackFile(dir, id, "sgpl") ?: return
        val normalized = JSONObject(json.toString()).put("format", SGPL_WIRE_FORMAT)
        runCatching { file.writeText(normalized.toString(2), StandardCharsets.UTF_8) }
    }

    private fun readPlaylistFile(context: Context?, id: String): String? {
        if (!isSafeTrackId(id)) return null
        val file = safeTrackFile(File(context?.filesDir ?: return null, "playlists"), id, "sgpl")
            ?: return null
        return runCatching { file.readText(StandardCharsets.UTF_8) }.getOrNull()
            ?.takeIf { it.toByteArray(StandardCharsets.UTF_8).size <= MAX_JSON_BYTES }
    }

    private fun deletePlaylistFile(context: Context?, id: String) {
        val file = safeTrackFile(File(context?.filesDir ?: return, "playlists"), id, "sgpl")
            ?: return
        runCatching { file.delete() }
    }

    private fun scanAudio(context: Context?, file: File, meta: JSONObject?) {
        if (context == null) return
        try {
            val path = file.absolutePath
            MediaScannerConnection.scanFile(context, arrayOf(path), null) { _, _ ->
                if (meta == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return@scanFile
                val values = ContentValues().apply {
                    put(MediaStore.Audio.Media.TITLE, meta.optString("title"))
                    put(MediaStore.Audio.Media.ARTIST, meta.optString("artist"))
                    put(MediaStore.Audio.Media.ALBUM, meta.optString("album"))
                    put(MediaStore.Audio.Media.GENRE, meta.optString("genre"))
                    put(MediaStore.Audio.Media.YEAR, meta.optInt("year"))
                    put(MediaStore.Audio.Media.DURATION, meta.optLong("duration_ms"))
                }
                runCatching {
                    context.contentResolver.update(
                        MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
                        values, "${MediaStore.Audio.Media.DATA}=?", arrayOf(path),
                    )
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun readTimestamps(prefs: SharedPreferences?): Map<String, Long> = readLongMap(prefs, PREFS_TIMESTAMPS)

    private fun saveTimestamps(prefs: SharedPreferences, values: Map<String, Long>) =
        saveLongMap(prefs, PREFS_TIMESTAMPS, values)

    private fun overlayOf(prefs: SharedPreferences?): Map<String, SyncedTrack> {
        val text = prefs?.getString(PREFS_OVERLAY, null) ?: return emptyMap()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_PREFS_JSON_BYTES) return emptyMap()
        val root = runCatching { JSONObject(text) }.getOrNull() ?: return emptyMap()
        val out = HashMap<String, SyncedTrack>()
        root.keys().forEach { key ->
            root.optJSONObject(key)?.let { SyncedTrack.fromJson(it) }?.let { out[key] = it }
        }
        return out
    }

    private fun saveOverlay(prefs: SharedPreferences, entries: Map<String, SyncedTrack>) {
        val root = JSONObject()
        entries.toSortedMap().forEach { (key, value) -> root.put(key, value.toJson()) }
        val text = root.toString()
        if (text.toByteArray(StandardCharsets.UTF_8).size <= MAX_PREFS_JSON_BYTES) {
            prefs.edit().putString(PREFS_OVERLAY, text).apply()
        }
    }

    private fun readLongMap(prefs: SharedPreferences?, key: String): Map<String, Long> {
        val text = prefs?.getString(key, null) ?: return emptyMap()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_PREFS_JSON_BYTES) return emptyMap()
        val root = runCatching { JSONObject(text) }.getOrNull() ?: return emptyMap()
        return root.keys().asSequence().associateWith { runCatching { root.getLong(it) }.getOrDefault(0L) }
    }

    private fun saveLongMap(prefs: SharedPreferences, key: String, values: Map<String, Long>) {
        val root = JSONObject()
        values.toSortedMap().forEach { (k, v) -> root.put(k, v) }
        val text = root.toString()
        if (text.toByteArray(StandardCharsets.UTF_8).size <= MAX_PREFS_JSON_BYTES) {
            prefs.edit().putString(key, text).apply()
        }
    }

    private fun readIntMap(prefs: SharedPreferences?, key: String): Map<String, Int> {
        val text = prefs?.getString(key, null) ?: return emptyMap()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_PREFS_JSON_BYTES) return emptyMap()
        val root = runCatching { JSONObject(text) }.getOrNull() ?: return emptyMap()
        return root.keys().asSequence().associateWith { runCatching { root.getInt(it) }.getOrDefault(0) }
    }

    private fun readStringList(prefs: SharedPreferences?, key: String): List<String> {
        val text = prefs?.getString(key, null) ?: return emptyList()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_PREFS_JSON_BYTES) return emptyList()
        val arr = runCatching { JSONArray(text) }.getOrNull() ?: return emptyList()
        return (0 until arr.length()).map { arr.optString(it) }
    }

    private fun musicDir(repository: LibraryRepository): File? = try {
        val context = contextOf(repository) ?: return null
        context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
    } catch (_: Exception) {
        null
    }

    private fun contextOf(repository: LibraryRepository): Context? = try {
        val field = LibraryRepository::class.java.getDeclaredField("context")
        field.isAccessible = true
        field.get(repository) as? Context
    } catch (_: Exception) {
        null
    }

    private fun prefsOf(repository: LibraryRepository): SharedPreferences? = try {
        val field = LibraryRepository::class.java.getDeclaredField("prefs")
        field.isAccessible = true
        field.get(repository) as? SharedPreferences
    } catch (_: Exception) {
        null
    }

    private fun localDeviceName(): String = try {
        val name = Build.MODEL
        if (name.isBlank()) "android-peer" else name.take(MAX_ID_LEN)
    } catch (_: Exception) {
        "android-peer"
    }

    private fun stableId(value: String): String {
        var h = 0xcbf29ce484222325uL.toLong()
        for (b in value.replace("\\", "/").toByteArray(Charsets.UTF_8)) {
            h = (h xor (b.toLong() and 0xff))
            h *= 0x100000001b3L
        }
        return java.lang.Long.toHexString(h)
    }

    private fun extensionOf(path: String): String {
        val name = path.substringAfterLast('/').substringAfterLast('\\')
        val raw = name.substringAfterLast('.', "").lowercase()
        val ext = raw.takeWhile { it in 'a'..'z' || it in '0'..'9' }
        return ext.take(8).ifBlank { "mp3" }
    }

    private fun contentTypeFor(file: File): String = when (file.extension.lowercase()) {
        "mp3" -> "audio/mpeg"
        "wav" -> "audio/wav"
        "flac" -> "audio/flac"
        "ogg", "oga", "opus" -> "audio/ogg"
        "m4a", "mp4", "aac" -> "audio/mp4"
        "aiff", "aif" -> "audio/aiff"
        "wma" -> "audio/x-ms-wma"
        else -> "application/octet-stream"
    }

    private fun reason(status: Int): String = when (status) {
        200 -> "OK"
        206 -> "Partial Content"
        400 -> "Bad Request"
        401 -> "Unauthorized"
        404 -> "Not Found"
        411 -> "Length Required"
        413 -> "Payload Too Large"
        416 -> "Range Not Satisfiable"
        500 -> "Internal Server Error"
        else -> "Error"
    }

    private fun status(onStatus: (String) -> Unit, message: String) {
        runCatching { onStatus(message) }
    }

    private fun closeQuietly(socket: DatagramSocket?) {
        runCatching { socket?.close() }
    }

    private fun closeQuietly(socket: Socket) {
        runCatching { socket.close() }
    }

    private fun jsonObjects(array: JSONArray?): List<JSONObject> =
        if (array == null) emptyList() else (0 until array.length()).mapNotNull { array.optJSONObject(it) }

    private fun jsonArray(array: JSONArray?): JSONArray = array ?: JSONArray()

    private fun String?.ifNullOrBlank(fallback: String): String = if (this.isNullOrBlank()) fallback else this

    private fun isDigit(c: Char): Boolean = c in '0'..'9'

    private fun nowMs(): Long = System.currentTimeMillis()
}
