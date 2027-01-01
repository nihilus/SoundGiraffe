package com.soundgiraffe.app.data

import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import android.content.ContentValues
import android.content.Context
import android.content.SharedPreferences
import android.media.MediaScannerConnection
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import org.json.JSONObject
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.util.Base64
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

const val PEER_PROTOCOL_VERSION = 1

enum class PeerMessageType {
    HELLO,
    PLAYLIST,
    TRACK,
    CHUNK,
    DONE,
    ERROR,
}

data class PeerMessage(
    val type: PeerMessageType,
    val device: String,
    val payload: JSONObject = JSONObject(),
    val version: Int = PEER_PROTOCOL_VERSION,
)

data class ChunkStatus(
    val complete: Boolean,
    val trackId: String = "",
    val file: File? = null,
    val receivedChunks: Int = 0,
    val totalChunks: Int = 0,
    val bytesReceived: Long = 0L,
    val bytesAdded: Long = 0L,
    val totalBytes: Long = 0L,
    val filename: String = "",
)

data class SyncSummary(
    val peerDevice: String = "",
    val playlistsSent: Int = 0,
    val playlistsReceived: Int = 0,
    val tracksSent: Int = 0,
    val tracksReceived: Int = 0,
    val filesSent: Int = 0,
    val filesReceived: Int = 0,
    val bytesSent: Long = 0L,
    val bytesReceived: Long = 0L,
    val errors: List<String> = emptyList(),
)

data class PlaylistMergeResult(
    val accepted: Boolean,
    val playlists: List<Playlist>,
    val playlistId: String = "",
    val modifiedMs: Long = 0L,
    val storedModifiedMs: Long = 0L,
)

/**
 * Phone-to-phone SPP sync on top of [BluetoothSync].
 *
 * Lines are UTF-8 JSON envelopes `{v, type, device, payload}` terminated by `\n`,
 * bounded at 1 MiB per line and 512 MiB of decoded audio per session. Host and
 * client communicate in lock-step request/response pairs so a single SPP socket
 * never has concurrent writers or interleaved offers.
 */
object BluetoothPeerSync {
    const val MAX_LINE_BYTES = 1024 * 1024
    const val MAX_SESSION_BYTES = 512L * 1024 * 1024
    const val MAX_FILE_BYTES = 256L * 1024 * 1024
    const val DEFAULT_CHUNK_BYTES = 16_384

    private const val MAX_CHUNK_DATA_BYTES = 768 * 1024
    private const val MAX_CHUNKS = 65_536
    private const val MAX_ID_LEN = 128
    private const val MAX_DEVICE_LEN = 128
    private const val MAX_PLAYLIST_JSON_BYTES = 700 * 1024
    private const val MAX_TEXT_LEN = 4096
    private const val MAX_TIMESTAMPS_BYTES = 1024 * 1024
    private const val RESPONSE_TIMEOUT_MS = 30_000L
    private const val PREFS_TIMESTAMPS = "bt_peer_playlist_timestamps"
    private const val META_FILE = ".meta"
    private const val PART_PREFIX = "part-"

    fun encode(msg: PeerMessage): String {
        val line = JSONObject()
            .put("v", PEER_PROTOCOL_VERSION)
            .put("type", msg.type.name)
            .put("device", msg.device)
            .put("payload", msg.payload)
            .toString()
        if (line.indexOf('\n') >= 0 || line.indexOf('\r') >= 0) {
            throw IllegalArgumentException("JSON line must not contain line breaks")
        }
        if (line.toByteArray(StandardCharsets.UTF_8).size > MAX_LINE_BYTES) {
            throw IllegalArgumentException("JSON line exceeds $MAX_LINE_BYTES bytes")
        }
        return line
    }

    fun decode(line: String): PeerMessage {
        val trimmed = line.trimEnd('\r', '\n')
        if (trimmed.isBlank()) throw IllegalArgumentException("Empty sync line")
        if (trimmed.indexOf('\n') >= 0 || trimmed.indexOf('\r') >= 0) {
            throw IllegalArgumentException("Embedded line break in sync line")
        }
        if (trimmed.toByteArray(StandardCharsets.UTF_8).size > MAX_LINE_BYTES) {
            throw IllegalArgumentException("Sync line exceeds $MAX_LINE_BYTES bytes")
        }
        val root = try {
            JSONObject(trimmed)
        } catch (e: Exception) {
            throw IllegalArgumentException("Malformed JSON sync line", e)
        }
        val version = requireLong(root, "v", 1, 1).toInt()
        val typeName = requireString(root, "type", 32)
        val type = runCatching { PeerMessageType.valueOf(typeName) }
            .getOrElse { throw IllegalArgumentException("Unknown sync message type: $typeName") }
        val device = requireString(root, "device", MAX_DEVICE_LEN)
        val payload = root.opt("payload") as? JSONObject
            ?: throw IllegalArgumentException("Missing JSON object 'payload'")
        validatePayload(type, payload)
        return PeerMessage(type, device, payload, version)
    }

    /** Splits a regular file into base64 [CHUNK] lines suitable for [BluetoothSync.send]. */
    fun chunkFile(file: File, trackId: String, chunkBytes: Int = DEFAULT_CHUNK_BYTES): List<String> {
        if (!isSafeTrackId(trackId)) throw IllegalArgumentException("Unsafe track id: $trackId")
        val safeId = trackId
        if (chunkBytes <= 0 || chunkBytes > MAX_CHUNK_DATA_BYTES) {
            throw IllegalArgumentException("chunkBytes must be in 1..$MAX_CHUNK_DATA_BYTES")
        }
        if (!file.isFile || Files.isSymbolicLink(file.toPath())) {
            throw IOException("Not a regular file: ${file.path}")
        }
        val size = file.length()
        if (size > MAX_FILE_BYTES) throw IOException("File exceeds $MAX_FILE_BYTES bytes")
        val total = maxOf(1L, (size + chunkBytes - 1L) / chunkBytes)
        if (total > MAX_CHUNKS) throw IllegalArgumentException("Too many chunks: $total")
        val filename = sanitizeAudioFileName(file.name, "$safeId.bin")
        val out = ArrayList<String>(total.toInt())
        val buffer = ByteArray(chunkBytes)
        FileInputStream(file).use { input ->
            var index = 0
            while (index < total) {
                var read = 0
                while (read < chunkBytes) {
                    val n = input.read(buffer, read, chunkBytes - read)
                    if (n < 0) break
                    read += n
                }
                val payload = JSONObject()
                    .put("track_id", safeId)
                    .put("index", index)
                    .put("total", total)
                    .put("bytes", read)
                    .put("filename", filename)
                    .put("data", Base64.getEncoder().encodeToString(buffer.copyOf(read)))
                out += encode(PeerMessage(PeerMessageType.CHUNK, "peer", payload))
                index++
            }
        }
        return out
    }

    /**
     * Stores one [CHUNK] line in a staging directory under [destDir] and assembles
     * the final file once all chunks and byte counts are verified.
     */
    fun writeChunk(destDir: File, line: String): ChunkStatus {
        val msg = decode(line)
        if (msg.type != PeerMessageType.CHUNK) {
            throw IllegalArgumentException("Expected CHUNK message, got ${msg.type}")
        }
        val p = msg.payload
        val trackId = requireSafeTrackId(p, "track_id")
        val index = requireLong(p, "index", 0, MAX_CHUNKS - 1L).toInt()
        val total = requireLong(p, "total", 1, MAX_CHUNKS.toLong()).toInt()
        if (index >= total) throw IllegalArgumentException("Chunk index $index >= total $total")
        val expectedBytes = requireLong(p, "bytes", 0, MAX_CHUNK_DATA_BYTES.toLong())
        val rawData = requireString(p, "data", MAX_LINE_BYTES)
        val data = decodeBase64(rawData)
        if (data.size.toLong() != expectedBytes) {
            throw IllegalArgumentException("Chunk $index byte count $expectedBytes != decoded ${data.size}")
        }
        val filename = if (p.has("filename")) {
            val raw = requireString(p, "filename", MAX_ID_LEN)
            if (!isSafeAudioFileName(raw)) throw IllegalArgumentException("Unsafe audio filename: $raw")
            raw
        } else {
            "$trackId.bin"
        }
        return assembleChunk(destDir, trackId, index, total, expectedBytes, filename, data)
    }

    /** Encoded [PLAYLIST] offers for the local library, in SgplCodec version 1 format. */
    fun offerPlaylists(repository: LibraryRepository, device: String = "phone"): List<String> {
        val prefs = prefsOf(repository)
        val timestamps = prefs?.let(::readPlaylistTimestamps)?.toMutableMap() ?: mutableMapOf()
        val tracksById = repository.loadLocalTracks().associateBy { it.id }
        val now = System.currentTimeMillis()
        val out = ArrayList<String>()
        for (playlist in repository.playlists()) {
            val sgpl = SgplCodec.fromTracks(
                playlist.name,
                playlist.trackIds.mapNotNull { tracksById[it] },
            )
            val revision = timestamps[playlist.id] ?: now
            val obj = JSONObject(SgplCodec.toJson(sgpl))
                .put("id", playlist.id)
                .put("auto", playlist.auto)
                .put("created_ms", revision)
                .put("modified_ms", revision)
            out += encode(
                PeerMessage(
                    PeerMessageType.PLAYLIST,
                    device,
                    JSONObject().put("json", obj.toString()),
                ),
            )
            timestamps[playlist.id] = revision
        }
        if (prefs != null) savePlaylistTimestamps(prefs, timestamps)
        return out
    }

    /** Extracts the playlist id and `modified_ms` from a version 1 `.sgpl` JSON string. */
    fun parsePlaylistRevision(json: String): Pair<String, Long>? {
        val root = JSONObject(json)
        val sgpl = SgplCodec.fromJson(json)
        val id = root.optString("id").ifBlank { sgpl.name }.ifBlank { return null }
        val modifiedMs = root.optLong("modified_ms", 0L)
        return id to modifiedMs
    }

    /** Pure last-write-wins playlist merge driven by `modified_ms` timestamps. */
    fun mergePlaylistState(
        json: String,
        localPlaylists: List<Playlist>,
        storedTimestamps: Map<String, Long>,
    ): PlaylistMergeResult {
        val (id, modifiedMs) = parsePlaylistRevision(json)
            ?: return PlaylistMergeResult(false, localPlaylists)
        val stored = storedTimestamps[id] ?: 0L
        if (modifiedMs <= 0L || modifiedMs <= stored) {
            return PlaylistMergeResult(false, localPlaylists, id, modifiedMs, stored)
        }
        val sgpl = SgplCodec.fromJson(json)
        val root = JSONObject(json)
        val auto = sgpl.rules != null || root.optBoolean("auto")
        val trackIds = sgpl.entries.map { it.trackId }.filter { it.isNotBlank() }
        val merged = Playlist(
            id = id,
            name = sgpl.name.ifBlank { "Untitled" },
            trackIds = trackIds,
            auto = auto,
        )
        val updated = localPlaylists.toMutableList()
        val index = updated.indexOfFirst { it.id == merged.id || it.name == merged.name }
        if (index >= 0) updated[index] = merged else updated += merged
        return PlaylistMergeResult(true, updated, id, modifiedMs, stored)
    }

    /** Merges a received [PLAYLIST] `.sgpl` JSON string using SharedPreferences LWW timestamps. */
    fun mergePlaylist(json: String, repository: LibraryRepository): Boolean {
        val prefs = prefsOf(repository) ?: return false
        val result = mergePlaylistState(json, repository.playlists(), readPlaylistTimestamps(prefs))
        if (!result.accepted) return false
        repository.savePlaylists(result.playlists)
        val timestamps = readPlaylistTimestamps(prefs).toMutableMap()
        timestamps[result.playlistId] = result.modifiedMs
        savePlaylistTimestamps(prefs, timestamps)
        return true
    }

    /** Starts an SPP server offering the local library; callers may close the returned socket. */
    fun hostSession(
        repository: LibraryRepository,
        onStatus: (String) -> Unit,
    ): BluetoothServerSocket? {
        val engine = SyncEngine(repository, onStatus)
        return try {
            BluetoothSync.startServer { line ->
                try {
                    val msg = decode(line)
                    engine.handleHostMessage(msg)
                } catch (e: SecurityException) {
                    onStatus("Bluetooth permission denied: ${e.message ?: "BLUETOOTH_CONNECT"}")
                    encode(PeerMessage(PeerMessageType.ERROR, "", messagePayload("Bluetooth permission denied")))
                } catch (e: Exception) {
                    onStatus("Peer sync error: ${e.message ?: "invalid message"}")
                    encode(PeerMessage(PeerMessageType.ERROR, "", messagePayload(e.message ?: "sync failed")))
                }
            }
        } catch (e: SecurityException) {
            onStatus("Bluetooth permission denied (BLUETOOTH_CONNECT); grant Nearby devices access")
            null
        }
    }

    /** Connects to a peer, exchanges offers in both directions and returns the sync summary. */
    fun connectAndSync(
        address: String,
        repository: LibraryRepository,
        onStatus: (String) -> Unit,
    ): Result<SyncSummary> {
        val engine = SyncEngine(repository, onStatus)
        val incoming = LinkedBlockingQueue<Result<String>>()
        val socket = try {
            BluetoothSync.connect(address) { line ->
                incoming.offer(Result.success(line))
            }
        } catch (e: SecurityException) {
            return Result.failure(permissionError("connecting to $address", e))
        } catch (e: IOException) {
            return Result.failure(IOException("Bluetooth SPP connection to $address failed", e))
        } ?: return Result.failure(IOException("Could not connect to $address over Bluetooth SPP"))

        val errors = mutableListOf<String>()
        return try {
            val localDevice = localDeviceName()
            val offers = engine.buildOffers(localDevice)
            val sent = SentCounts()
            val hello = PeerMessage(
                PeerMessageType.HELLO,
                localDevice,
                JSONObject()
                    .put("device_name", localDevice)
                    .put("library_count", runCatching { repository.loadLocalTracks().size }.getOrDefault(0))
                    .put("playlist_count", runCatching { repository.playlists().size }.getOrDefault(0)),
            )
            val greeting = exchange(socket, incoming, hello)
            if (greeting.type == PeerMessageType.ERROR) {
                return Result.failure(IOException("Peer rejected HELLO: ${greeting.payload.optString("message")}"))
            }
            if (greeting.type != PeerMessageType.HELLO) {
                return Result.failure(IOException("Expected HELLO response, got ${greeting.type}"))
            }
            engine.session.peerDevice = greeting.device
            onStatus("Connected to ${greeting.device}")

            while (offers.isNotEmpty()) {
                val offer = offers.removeFirst()
                val offerMsg = decode(offer)
                val reply = exchange(socket, incoming, offerMsg)
                countSent(sent, offerMsg)
                if (reply.type == PeerMessageType.ERROR) {
                    errors += reply.payload.optString("message")
                    if (sent.bytes + engine.session.bytesSent >= MAX_SESSION_BYTES) break
                }
            }
            onStatus("Sent ${sent.playlists} playlists, ${sent.tracks} tracks, ${sent.files} files")

            var response = exchange(socket, incoming, doneMessage(localDevice, "pull", sent))
            while (true) {
                when (response.type) {
                    PeerMessageType.PLAYLIST, PeerMessageType.TRACK, PeerMessageType.CHUNK -> {
                        engine.handleIncoming(response)
                        response = exchange(socket, incoming, doneMessage(localDevice, "ack", sent))
                    }
                    PeerMessageType.ERROR -> {
                        errors += response.payload.optString("message")
                        break
                    }
                    PeerMessageType.DONE -> break
                    else -> {
                        errors += "Unexpected ${response.type} from peer"
                        break
                    }
                }
            }
            Result.success(engine.summary(sent, errors))
        } catch (e: SecurityException) {
            Result.failure(permissionError("syncing over SPP", e))
        } catch (e: Exception) {
            Result.failure(IOException("Bluetooth peer sync failed: ${e.message ?: "I/O error"}", e))
        } finally {
            closeQuietly(socket)
        }
    }

    private fun exchange(
        socket: BluetoothSocket,
        incoming: LinkedBlockingQueue<Result<String>>,
        msg: PeerMessage,
    ): PeerMessage {
        val sent = BluetoothSync.send(socket, encode(msg))
        if (sent.isFailure) {
            val error = sent.exceptionOrNull()!!
            if (error is SecurityException) throw permissionError("sending ${msg.type}", error)
            throw IOException("Bluetooth SPP send failed: ${error.message ?: "I/O error"}", error)
        }
        val line = incoming.poll(RESPONSE_TIMEOUT_MS, TimeUnit.MILLISECONDS)
            ?.getOrThrow()
            ?: throw IOException("Timed out after ${RESPONSE_TIMEOUT_MS / 1000}s waiting for ${msg.type} response")
        return decode(line)
    }

    private fun doneMessage(device: String, phase: String, sent: SentCounts): PeerMessage =
        PeerMessage(
            PeerMessageType.DONE,
            device,
            JSONObject()
                .put("phase", phase)
                .put("playlists", sent.playlists)
                .put("tracks", sent.tracks)
                .put("files", sent.files)
                .put("bytes", sent.bytes),
        )

    private fun countSent(sent: SentCounts, msg: PeerMessage) {
        when (msg.type) {
            PeerMessageType.PLAYLIST -> sent.playlists++
            PeerMessageType.TRACK -> sent.tracks++
            PeerMessageType.CHUNK -> {
                val bytes = msg.payload.optLong("bytes", 0L)
                if (sent.chunkIds.add(msg.payload.optString("track_id"))) sent.files++
                sent.bytes += bytes
            }
            else -> Unit
        }
    }

    private class SentCounts {
        var playlists = 0
        var tracks = 0
        var files = 0
        var bytes = 0L
        val chunkIds = HashSet<String>()
    }

    private class PeerSession(var peerDevice: String = "") {
        val offers = ArrayDeque<String>()
        var bytesSent = 0L
        var bytesReceived = 0L
        var playlistsReceived = 0
        var tracksReceived = 0
        var filesReceived = 0
        val trackMeta = mutableMapOf<String, PeerTrackMeta>()
    }

    private data class PeerTrackMeta(
        val filename: String,
        val title: String,
        val artist: String,
        val album: String,
        val genre: String,
        val year: Int,
        val durationMs: Long,
        val rating: Int,
        val playCount: Int,
    )

    private class SyncEngine(
        private val repository: LibraryRepository,
        private val onStatus: (String) -> Unit,
    ) {
        val session = PeerSession()
        private val context: Context? = contextOf(repository)
        private val musicDir: File? = try {
            context?.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
        } catch (_: Exception) {
            null
        }

        fun buildOffers(device: String): ArrayDeque<String> {
            val queue = ArrayDeque<String>()
            val playlists = offerPlaylists(repository, device)
            playlists.forEach(queue::addLast)
            var plannedBytes = 0L
            val tracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
            for (track in tracks) {
                val safeId = track.id.takeIf(::isSafeTrackId) ?: continue
                val source = findAudioFile(track, musicDir)
                val filename = source?.let { sanitizeAudioFileName(it.name, "$safeId.bin") }
                    ?: sanitizeAudioFileName(track.path.substringAfterLast('/'), "$safeId.bin")
                val payload = JSONObject()
                    .put("id", safeId)
                    .put("title", track.title)
                    .put("artist", track.artist)
                    .put("album", track.album)
                    .put("genre", track.genre)
                    .put("year", track.year)
                    .put("duration_ms", track.durationMs)
                    .put("rating", track.rating)
                    .put("play_count", track.playCount)
                    .put("filename", filename)
                queue += encode(PeerMessage(PeerMessageType.TRACK, device, payload))
                if (source == null) continue
                val lines = try {
                    chunkFile(source, safeId)
                } catch (_: Exception) {
                    continue
                }
                val bytes = source.length()
                if (plannedBytes + bytes > MAX_SESSION_BYTES) break
                plannedBytes += bytes
                lines.forEach(queue::addLast)
            }
            return queue
        }

        fun handleHostMessage(msg: PeerMessage): String {
            val device = msg.device.ifBlank { "peer" }
            if (msg.type == PeerMessageType.HELLO) {
                session.peerDevice = device
                session.offers.clear()
                session.bytesSent = 0L
                session.bytesReceived = 0L
                session.playlistsReceived = 0
                session.tracksReceived = 0
                session.filesReceived = 0
                session.trackMeta.clear()
                session.offers.addAll(buildOffers(localDeviceName()))
                onStatus("Peer $device connected; ${session.offers.size} items offered")
                return encode(
                    PeerMessage(
                        PeerMessageType.HELLO,
                        localDeviceName(),
                        JSONObject()
                            .put("device_name", localDeviceName())
                            .put("library_count", runCatching { repository.loadLocalTracks().size }.getOrDefault(0))
                            .put("playlist_count", runCatching { repository.playlists().size }.getOrDefault(0)),
                    ),
                )
            }
            if (msg.type == PeerMessageType.DONE) {
                return pullNextOffer()
            }
            if (msg.type == PeerMessageType.ERROR) {
                onStatus("Peer $device error: ${msg.payload.optString("message")}")
                return encode(PeerMessage(PeerMessageType.DONE, localDeviceName(), JSONObject().put("phase", "complete")))
            }
            handleIncoming(msg)
            return pullNextOffer()
        }

        private fun pullNextOffer(): String {
            while (session.offers.isNotEmpty()) {
                val offer = session.offers.removeFirst()
                val offerMsg = decode(offer)
                if (offerMsg.type == PeerMessageType.CHUNK) {
                    val bytes = offerMsg.payload.optLong("bytes", 0L)
                    if (session.bytesSent + bytes > MAX_SESSION_BYTES) {
                        session.offers.clear()
                        return encode(
                            PeerMessage(
                                PeerMessageType.ERROR,
                                localDeviceName(),
                                messagePayload("Session transfer cap of $MAX_SESSION_BYTES bytes exceeded"),
                            ),
                        )
                    }
                    session.bytesSent += bytes
                }
                return offer
            }
            onStatus(
                "Sync with ${session.peerDevice} complete: " +
                    "${session.playlistsReceived} playlists, ${session.tracksReceived} tracks, " +
                    "${session.filesReceived} files received",
            )
            return encode(
                PeerMessage(
                    PeerMessageType.DONE,
                    localDeviceName(),
                    JSONObject()
                        .put("phase", "complete")
                        .put("playlists", session.playlistsReceived)
                        .put("tracks", session.tracksReceived)
                        .put("files", session.filesReceived)
                        .put("bytes", session.bytesReceived),
                ),
            )
        }

        fun handleIncoming(msg: PeerMessage) {
            when (msg.type) {
                PeerMessageType.PLAYLIST -> {
                    val json = requireString(msg.payload, "json", MAX_PLAYLIST_JSON_BYTES)
                    if (mergePlaylist(json, repository)) {
                        session.playlistsReceived++
                        val name = parsePlaylistRevision(json)?.first ?: "playlist"
                        onStatus("Received playlist $name")
                    }
                }
                PeerMessageType.TRACK -> {
                    val id = requireSafeTrackId(msg.payload, "id")
                    val meta = PeerTrackMeta(
                        filename = requireString(msg.payload, "filename", MAX_ID_LEN).also {
                            if (!isSafeAudioFileName(it)) throw IllegalArgumentException("Unsafe audio filename: $it")
                        },
                        title = requireString(msg.payload, "title", MAX_TEXT_LEN),
                        artist = requireString(msg.payload, "artist", MAX_TEXT_LEN),
                        album = requireString(msg.payload, "album", MAX_TEXT_LEN),
                        genre = requireString(msg.payload, "genre", MAX_TEXT_LEN),
                        year = requireLong(msg.payload, "year", 0, 9999).toInt(),
                        durationMs = requireLong(msg.payload, "duration_ms", 0, Long.MAX_VALUE),
                        rating = requireLong(msg.payload, "rating", 0, 5).toInt(),
                        playCount = requireLong(msg.payload, "play_count", 0, Int.MAX_VALUE.toLong()).toInt(),
                    )
                    session.trackMeta[id] = meta
                    session.tracksReceived++
                    if (meta.rating > 0 && repository.ratingOf(id) == 0) {
                        repository.setRating(id, meta.rating)
                    }
                    onStatus("Received metadata for ${meta.title.ifBlank { id }}")
                }
                PeerMessageType.CHUNK -> {
                    val destDir = musicDir
                        ?: throw IOException("App external music directory unavailable")
                    if (!destDir.isDirectory && !destDir.mkdirs()) {
                        throw IOException("Cannot create music directory: ${destDir.path}")
                    }
                    val bytes = requireLong(msg.payload, "bytes", 0, MAX_CHUNK_DATA_BYTES.toLong())
                    if (session.bytesReceived + bytes > MAX_SESSION_BYTES) {
                        throw IOException("Session transfer cap of $MAX_SESSION_BYTES bytes exceeded")
                    }
                    val status = writeChunk(destDir, encode(msg))
                    session.bytesReceived += status.bytesAdded
                    if (status.complete && status.file != null) {
                        session.filesReceived++
                        scanAudio(context, status.file, session.trackMeta[status.trackId])
                        onStatus("Received ${status.file.name} (${status.totalBytes} bytes)")
                    }
                }
                else -> Unit
            }
        }

        fun summary(sent: SentCounts, errors: List<String>): SyncSummary = SyncSummary(
            peerDevice = session.peerDevice,
            playlistsSent = sent.playlists,
            playlistsReceived = session.playlistsReceived,
            tracksSent = sent.tracks,
            tracksReceived = session.tracksReceived,
            filesSent = sent.files,
            filesReceived = session.filesReceived,
            bytesSent = sent.bytes,
            bytesReceived = session.bytesReceived,
            errors = errors,
        )
    }

    private fun assembleChunk(
        destDir: File,
        trackId: String,
        index: Int,
        total: Int,
        bytes: Long,
        filename: String,
        data: ByteArray,
    ): ChunkStatus {
        if (!destDir.isDirectory && !destDir.mkdirs()) {
            throw IOException("Cannot create destination directory: ${destDir.path}")
        }
        val partDir = File(destDir, ".$trackId.parts")
        verifyConfined(destDir, partDir)
        val finalFile = File(destDir, filename)
        verifyConfined(destDir, finalFile)
        if (!partDir.exists() && finalFile.isFile && !Files.isSymbolicLink(finalFile.toPath())) {
            val offset = if (index == total - 1) finalFile.length() - bytes else index.toLong() * bytes
            if (offset >= 0 && offset + bytes <= finalFile.length() &&
                segmentMatches(finalFile, offset, data)
            ) {
                return ChunkStatus(
                    complete = true,
                    trackId = trackId,
                    file = finalFile,
                    receivedChunks = total,
                    totalChunks = total,
                    bytesReceived = finalFile.length(),
                    bytesAdded = 0L,
                    totalBytes = finalFile.length(),
                    filename = filename,
                )
            }
        }
        if (!partDir.isDirectory && !partDir.mkdirs()) {
            throw IOException("Cannot create chunk staging directory: ${partDir.path}")
        }
        val metaFile = File(partDir, META_FILE)
        var meta = readMeta(metaFile)
        if (meta == null || meta.optInt("total", -1) != total ||
            meta.optString("track_id") != trackId || meta.optString("filename") != filename
        ) {
            deleteRecursively(partDir)
            if (!partDir.mkdirs()) throw IOException("Cannot recreate chunk staging directory")
            meta = JSONObject()
                .put("track_id", trackId)
                .put("total", total)
                .put("filename", filename)
                .put("sizes", JSONObject())
        }
        val sizes = meta.getJSONObject("sizes")
        val existing = if (sizes.has(index.toString())) sizes.getLong(index.toString()) else -1L
        if (existing >= 0 && existing != bytes) {
            throw IllegalArgumentException("Conflicting size for chunk $index of $trackId")
        }
        val bytesAdded = if (existing >= 0) 0L else bytes
        val partFile = File(partDir, "$PART_PREFIX$index")
        verifyConfined(partDir, partFile)
        val tmpPart = File(partDir, ".$index.tmp")
        try {
            FileOutputStream(tmpPart).use { output ->
                output.write(data)
                output.flush()
            }
            if (partFile.exists() && !partFile.delete()) throw IOException("Cannot replace chunk $index")
            if (!tmpPart.renameTo(partFile)) throw IOException("Cannot store chunk $index")
        } finally {
            if (tmpPart.exists()) tmpPart.delete()
        }
        sizes.put(index.toString(), bytes)
        writeMeta(metaFile, meta)

        val received = sizes.length()
        val bytesReceived = sizes.keys().asSequence().sumOf { sizes.getLong(it) }
        if (received < total) {
            return ChunkStatus(
                complete = false,
                trackId = trackId,
                receivedChunks = received,
                totalChunks = total,
                bytesReceived = bytesReceived,
                bytesAdded = bytesAdded,
                filename = filename,
            )
        }
        var totalBytes = 0L
        for (i in 0 until total) {
            if (!sizes.has(i.toString())) throw IOException("Missing chunk $i of $trackId")
            val expected = sizes.getLong(i.toString())
            val part = File(partDir, "$PART_PREFIX$i")
            if (!part.isFile || part.length() != expected) {
                throw IOException("Chunk $i of $trackId is incomplete")
            }
            totalBytes += expected
        }
        if (totalBytes > MAX_FILE_BYTES) throw IOException("Assembled file exceeds $MAX_FILE_BYTES bytes")
        val assembling = File(destDir, ".$filename.assembling")
        try {
            FileOutputStream(assembling).use { output ->
                for (i in 0 until total) {
                    FileInputStream(File(partDir, "$PART_PREFIX$i")).use { input ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buffer)
                            if (n < 0) break
                            output.write(buffer, 0, n)
                        }
                    }
                }
                output.flush()
            }
            if (assembling.length() != totalBytes) throw IOException("Assembled size mismatch for $filename")
            if (finalFile.exists()) {
                if (!finalFile.isFile || Files.isSymbolicLink(finalFile.toPath()) || !finalFile.delete()) {
                    throw IOException("Cannot replace $filename")
                }
            }
            if (!assembling.renameTo(finalFile)) throw IOException("Cannot write $filename")
        } finally {
            if (assembling.exists()) assembling.delete()
        }
        deleteRecursively(partDir)
        return ChunkStatus(
            complete = true,
            trackId = trackId,
            file = finalFile,
            receivedChunks = total,
            totalChunks = total,
            bytesReceived = totalBytes,
            bytesAdded = bytesAdded,
            totalBytes = totalBytes,
            filename = filename,
        )
    }

    private fun segmentMatches(file: File, offset: Long, expected: ByteArray): Boolean {
        if (expected.isEmpty()) return true
        FileInputStream(file).use { input ->
            if (input.skip(offset) != offset) return false
            val buffer = ByteArray(expected.size)
            var read = 0
            while (read < expected.size) {
                val n = input.read(buffer, read, expected.size - read)
                if (n < 0) return false
                read += n
            }
            return buffer.contentEquals(expected)
        }
    }

    private fun readMeta(file: File): JSONObject? = try {
        JSONObject(String(FileInputStream(file).use { it.readBytes() }, StandardCharsets.UTF_8))
    } catch (_: Exception) {
        null
    }

    private fun writeMeta(file: File, meta: JSONObject) {
        val tmp = File(file.parentFile, ".${file.name}.tmp")
        try {
            FileOutputStream(tmp).use { it.write(meta.toString().toByteArray(StandardCharsets.UTF_8)); it.flush() }
            if (file.exists() && !file.delete()) throw IOException("Cannot replace chunk metadata")
            if (!tmp.renameTo(file)) throw IOException("Cannot write chunk metadata")
        } finally {
            if (tmp.exists()) tmp.delete()
        }
    }

    private fun deleteRecursively(dir: File) {
        if (!dir.exists()) return
        dir.listFiles()?.forEach { child ->
            if (child.isDirectory && !Files.isSymbolicLink(child.toPath())) deleteRecursively(child)
            else child.delete()
        }
        dir.delete()
    }

    private fun verifyConfined(parent: File, child: File) {
        val base = parent.canonicalFile
        val resolved = child.canonicalFile
        if (resolved.parentFile != base) {
            throw IllegalArgumentException("Path escapes destination directory: ${child.name}")
        }
    }

    fun isSafeTrackId(id: String): Boolean =
        id.isNotEmpty() && id.length <= MAX_ID_LEN && !id.startsWith('.') &&
            !id.contains("..") && !id.contains('/') && !id.contains('\\') &&
            !id.contains('\u0000') && id.all(::isSegmentChar)

    fun isSafeAudioFileName(name: String): Boolean =
        name.isNotEmpty() && name.length <= MAX_ID_LEN && !name.startsWith('.') &&
            !name.contains("..") && !name.contains('/') && !name.contains('\\') &&
            !name.contains('\u0000') && name.all { isSegmentChar(it) || it == '.' }

    fun sanitizeAudioFileName(raw: String, fallback: String = "audio.mp3"): String {
        val cleaned = buildString(MAX_ID_LEN) {
            for (c in raw.trim().take(MAX_ID_LEN)) {
                append(if (isSegmentChar(c) || c == '.') c else '_')
            }
        }.trim('_').trim('.')
        val safe = if (cleaned.isEmpty() || cleaned.startsWith('.') || cleaned.contains("..")) {
            fallback
        } else {
            cleaned
        }
        return if (isSafeAudioFileName(safe)) safe else fallback
    }

    private fun isSegmentChar(c: Char): Boolean =
        c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '-' || c == '_'

    private fun validatePayload(type: PeerMessageType, p: JSONObject) {
        when (type) {
            PeerMessageType.HELLO -> {
                requireString(p, "device_name", MAX_DEVICE_LEN)
                requireLong(p, "library_count", 0, Int.MAX_VALUE.toLong())
                requireLong(p, "playlist_count", 0, Int.MAX_VALUE.toLong())
            }
            PeerMessageType.PLAYLIST -> {
                val json = requireString(p, "json", MAX_PLAYLIST_JSON_BYTES)
                if (json.toByteArray(StandardCharsets.UTF_8).size > MAX_PLAYLIST_JSON_BYTES) {
                    throw IllegalArgumentException("Playlist JSON exceeds $MAX_PLAYLIST_JSON_BYTES bytes")
                }
                SgplCodec.fromJson(json)
                optionalLong(p, "modified_ms", 0, Long.MAX_VALUE)
            }
            PeerMessageType.TRACK -> {
                requireSafeTrackId(p, "id")
                requireString(p, "title", MAX_TEXT_LEN)
                requireString(p, "artist", MAX_TEXT_LEN)
                requireString(p, "album", MAX_TEXT_LEN)
                requireString(p, "genre", MAX_TEXT_LEN)
                requireLong(p, "year", 0, 9999)
                requireLong(p, "duration_ms", 0, Long.MAX_VALUE)
                requireLong(p, "rating", 0, 5)
                requireLong(p, "play_count", 0, Int.MAX_VALUE.toLong())
                val filename = requireString(p, "filename", MAX_ID_LEN)
                if (!isSafeAudioFileName(filename)) throw IllegalArgumentException("Unsafe audio filename: $filename")
            }
            PeerMessageType.CHUNK -> {
                requireSafeTrackId(p, "track_id")
                val index = requireLong(p, "index", 0, MAX_CHUNKS - 1L)
                val total = requireLong(p, "total", 1, MAX_CHUNKS.toLong())
                if (index >= total) throw IllegalArgumentException("Chunk index $index >= total $total")
                val bytes = requireLong(p, "bytes", 0, MAX_CHUNK_DATA_BYTES.toLong())
                val data = requireString(p, "data", MAX_LINE_BYTES)
                if (decodeBase64(data).size.toLong() != bytes) {
                    throw IllegalArgumentException("Chunk byte count does not match base64 data")
                }
                if (p.has("filename")) {
                    val filename = requireString(p, "filename", MAX_ID_LEN)
                    if (!isSafeAudioFileName(filename)) throw IllegalArgumentException("Unsafe audio filename: $filename")
                }
            }
            PeerMessageType.DONE -> {
                optionalLong(p, "playlists", 0, Int.MAX_VALUE.toLong())
                optionalLong(p, "tracks", 0, Int.MAX_VALUE.toLong())
                optionalLong(p, "files", 0, Int.MAX_VALUE.toLong())
                optionalLong(p, "bytes", 0, Long.MAX_VALUE)
                optionalLong(p, "chunks", 0, Int.MAX_VALUE.toLong())
                optionalString(p, "phase", 32)
            }
            PeerMessageType.ERROR -> {
                requireString(p, "message", 1024)
            }
        }
    }

    private fun requireSafeTrackId(obj: JSONObject, key: String): String {
        val value = requireString(obj, key, MAX_ID_LEN)
        if (!isSafeTrackId(value)) throw IllegalArgumentException("Unsafe track id in '$key': $value")
        return value
    }

    private fun requireString(obj: JSONObject, key: String, maxLen: Int): String {
        if (!obj.has(key)) throw IllegalArgumentException("Missing '$key'")
        val v = obj.get(key)
        if (v === JSONObject.NULL || v !is String) throw IllegalArgumentException("'$key' must be a string")
        if (v.length > maxLen) throw IllegalArgumentException("'$key' exceeds $maxLen characters")
        return v
    }

    private fun optionalString(obj: JSONObject, key: String, maxLen: Int): String? {
        if (!obj.has(key) || obj.get(key) === JSONObject.NULL) return null
        val v = obj.get(key)
        if (v !is String) throw IllegalArgumentException("'$key' must be a string")
        if (v.length > maxLen) throw IllegalArgumentException("'$key' exceeds $maxLen characters")
        return v
    }

    private fun requireLong(obj: JSONObject, key: String, min: Long, max: Long): Long {
        if (!obj.has(key)) throw IllegalArgumentException("Missing '$key'")
        return checkLong(obj.get(key), key, min, max)
    }

    private fun optionalLong(obj: JSONObject, key: String, min: Long, max: Long): Long? {
        if (!obj.has(key) || obj.get(key) === JSONObject.NULL) return null
        return checkLong(obj.get(key), key, min, max)
    }

    private fun checkLong(value: Any?, key: String, min: Long, max: Long): Long {
        if (value !is Number) throw IllegalArgumentException("'$key' must be a number")
        val d = value.toDouble()
        if (!d.isFinite() || d != kotlin.math.floor(d)) {
            throw IllegalArgumentException("'$key' must be an integer")
        }
        val n = value.toLong()
        if (n < min || n > max) throw IllegalArgumentException("'$key' out of range: $n")
        return n
    }

    private fun decodeBase64(text: String): ByteArray = try {
        Base64.getDecoder().decode(text)
    } catch (e: IllegalArgumentException) {
        throw IllegalArgumentException("Invalid base64 chunk data", e)
    }

    private fun messagePayload(message: String): JSONObject =
        JSONObject().put("message", message.take(1024))

    private fun localDeviceName(): String = try {
        val name = android.os.Build.MODEL
        if (name.isBlank()) "android-peer" else name.take(MAX_DEVICE_LEN)
    } catch (_: Exception) {
        "android-peer"
    }

    private fun findAudioFile(track: Track, musicDir: File?): File? {
        val safeId = isSafeTrackId(track.id) ?: return null
        val ext = extensionOf(track.path)
        val candidates = listOfNotNull(
            track.path.takeIf { it.isNotBlank() && !it.startsWith("content://") }?.let(::File),
            musicDir?.let { File(it, "$safeId.$ext") },
            musicDir?.let { dir ->
                dir.listFiles()?.firstOrNull {
                    it.isFile && it.name.startsWith("$safeId.") && isSafeAudioFileName(it.name)
                }
            },
        )
        return candidates.firstOrNull {
            try {
                it.isFile && !Files.isSymbolicLink(it.toPath()) && it.length() <= MAX_FILE_BYTES
            } catch (_: Exception) {
                false
            }
        }
    }

    private fun extensionOf(path: String): String {
        val name = path.substringAfterLast('/').substringAfterLast('\\')
        val raw = name.substringAfterLast('.', "").lowercase()
        val ext = raw.takeWhile { it in 'a'..'z' || it in '0'..'9' }
        return ext.take(8).ifBlank { "mp3" }
    }

    private fun scanAudio(context: Context?, file: File, meta: PeerTrackMeta?) {
        if (context == null) return
        val path = file.absolutePath
        try {
            MediaScannerConnection.scanFile(context, arrayOf(path), null) { _, _ ->
                if (meta == null) return@scanFile
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    val values = ContentValues().apply {
                        put(MediaStore.Audio.Media.TITLE, meta.title)
                        put(MediaStore.Audio.Media.ARTIST, meta.artist)
                        put(MediaStore.Audio.Media.ALBUM, meta.album)
                        put(MediaStore.Audio.Media.GENRE, meta.genre)
                        put(MediaStore.Audio.Media.YEAR, meta.year)
                        put(MediaStore.Audio.Media.DURATION, meta.durationMs)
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
        } catch (_: SecurityException) {
        } catch (_: Exception) {
        }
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

    private fun readPlaylistTimestamps(prefs: SharedPreferences): Map<String, Long> {
        val text = prefs.getString(PREFS_TIMESTAMPS, null) ?: return emptyMap()
        if (text.toByteArray(StandardCharsets.UTF_8).size > MAX_TIMESTAMPS_BYTES) return emptyMap()
        return runCatching {
            val root = JSONObject(text)
            root.keys().asSequence().associateWith { root.getLong(it) }
        }.getOrDefault(emptyMap())
    }

    private fun savePlaylistTimestamps(prefs: SharedPreferences, timestamps: Map<String, Long>) {
        val root = JSONObject()
        timestamps.toSortedMap().forEach { (key, value) -> root.put(key, value) }
        val text = root.toString()
        if (text.toByteArray(StandardCharsets.UTF_8).size <= MAX_TIMESTAMPS_BYTES) {
            prefs.edit().putString(PREFS_TIMESTAMPS, text).apply()
        }
    }

    private fun permissionError(action: String, e: SecurityException): IOException =
        IOException("Bluetooth permission denied (BLUETOOTH_CONNECT) while $action: ${e.message ?: "access denied"}", e)

    private fun closeQuietly(socket: BluetoothSocket) {
        try {
            socket.close()
        } catch (_: Exception) {
        }
    }
}
