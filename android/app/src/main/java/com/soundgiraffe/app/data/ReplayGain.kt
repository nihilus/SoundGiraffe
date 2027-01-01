package com.soundgiraffe.app.data

import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.InputStream
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.Locale
import kotlin.math.PI
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.tan

/** ReplayGain tags stored in ID3v2 TXXX/RVA2 frames. All values are optional. */
data class ReplayGainTags(
    val trackGainDb: Float? = null,
    val trackPeak: Float? = null,
    val albumGainDb: Float? = null,
    val albumPeak: Float? = null,
) {
    val isEmpty: Boolean
        get() = trackGainDb == null && trackPeak == null &&
            albumGainDb == null && albumPeak == null

    val preferredGainDb: Float?
        get() = trackGainDb ?: albumGainDb
}

/** Result of EBU R128 / ReplayGain loudness analysis. */
data class LoudnessReport(
    val integratedLufs: Float?,
    val peakDbfs: Float,
    val trackGainDb: Float?,
    val ebuGainDb: Float?,
)

const val DEFAULT_TARGET_LUFS = -18f
const val EBU_R128_TARGET_LUFS = -23f
const val GAIN_LIMIT_DB = 24f

/**
 * Pure Kotlin ReplayGain / EBU R128 support: ID3v2 tag parsing and writing plus
 * BS.1770 K-weighted loudness measurement. Mirrors the desktop `replaygain`
 * and `tagwrite` modules.
 */
object ReplayGain {
    const val DEFAULT_TARGET_LUFS = -18f
    const val EBU_R128_TARGET_LUFS = -23f
    const val GAIN_LIMIT_DB = 24f
    const val PEAK_FLOOR_DBFS = -120f
    const val MAX_TAG_BYTES = 32L * 1024L * 1024L
    const val MAX_ANALYSIS_BYTES = 64L * 1024L * 1024L

    const val TXXX_TRACK_GAIN = "REPLAYGAIN_TRACK_GAIN"
    const val TXXX_TRACK_PEAK = "REPLAYGAIN_TRACK_PEAK"
    const val TXXX_ALBUM_GAIN = "REPLAYGAIN_ALBUM_GAIN"
    const val TXXX_ALBUM_PEAK = "REPLAYGAIN_ALBUM_PEAK"

    private const val ID3_HEADER_BYTES = 10
    private const val MAX_ID3_FRAMES = 8192
    private const val ABSOLUTE_GATE_LUFS = -70.0
    private const val RELATIVE_GATE_LU = -10.0
    private const val LOUDNESS_OFFSET = -0.691
    private const val SURROUND_WEIGHT = 1.41

    private val REPLAY_GAIN_KEYS = setOf(
        TXXX_TRACK_GAIN,
        TXXX_TRACK_PEAK,
        TXXX_ALBUM_GAIN,
        TXXX_ALBUM_PEAK,
    )

    // ---- ReplayGain tag text helpers -------------------------------------

    fun parseGainDb(text: String?): Float? {
        if (text == null) return null
        var trimmed = text.trim()
        if (trimmed.isEmpty()) return null
        if (trimmed.length >= 2 &&
            trimmed.regionMatches(trimmed.length - 2, "db", 0, 2, ignoreCase = true)
        ) {
            trimmed = trimmed.substring(0, trimmed.length - 2).trim()
        }
        if (trimmed.isEmpty()) return null
        val value = trimmed.toFloatOrNull() ?: return null
        return if (value.isFinite()) value else null
    }

    fun formatGainDb(db: Float): String {
        val value = if (db.isFinite()) db else 0f
        return String.format(Locale.US, "%.2f dB", value)
    }

    fun parsePeak(text: String?): Float? {
        if (text == null) return null
        val value = text.trim().toFloatOrNull() ?: return null
        return if (value.isFinite() && value >= 0f) value else null
    }

    fun formatPeak(peak: Float): String {
        val value = if (peak.isFinite()) peak else 0f
        return String.format(Locale.US, "%.6f", value)
    }

    fun parseReplayGainFromTxxx(frames: Map<String, String>): ReplayGainTags {
        val normalized = HashMap<String, String>(frames.size)
        for ((key, value) in frames) {
            val normalizedKey = key.trim().uppercase(Locale.US)
            if (normalizedKey.isNotEmpty()) normalized[normalizedKey] = value
        }
        return ReplayGainTags(
            trackGainDb = parseGainDb(normalized[TXXX_TRACK_GAIN]),
            trackPeak = parsePeak(normalized[TXXX_TRACK_PEAK]),
            albumGainDb = parseGainDb(normalized[TXXX_ALBUM_GAIN]),
            albumPeak = parsePeak(normalized[TXXX_ALBUM_PEAK]),
        )
    }

    // ---- ID3v2 reading ---------------------------------------------------

    /** Parses ReplayGain tags from leading ID3v2 bytes, or null when absent. */
    fun parseReplayGainId3(id3Bytes: ByteArray): ReplayGainTags? {
        var txxx: MutableMap<String, String>? = null
        var rva2TrackGain: Float? = null
        var rva2AlbumGain: Float? = null
        val info = scanId3Tag(id3Bytes) { id, data, start, end, unsync ->
            when (id) {
                "TXXX" -> {
                    val payload = extractPayload(data, start, end, unsync)
                    val decoded = decodeTxxx(payload) ?: return@scanId3Tag
                    val description = decoded.first.trim()
                    if (description.isNotEmpty()) {
                        val map = txxx ?: HashMap<String, String>().also { txxx = it }
                        if (!map.containsKey(description)) map[description] = decoded.second
                    }
                }
                "RVA2" -> {
                    val payload = extractPayload(data, start, end, unsync)
                    val parsed = decodeRva2(payload) ?: return@scanId3Tag
                    when (parsed.identification) {
                        "track" -> if (rva2TrackGain == null) rva2TrackGain = parsed.gainDb
                        "album" -> if (rva2AlbumGain == null) rva2AlbumGain = parsed.gainDb
                    }
                }
            }
        } ?: return null
        val fromTxxx = parseReplayGainFromTxxx(txxx ?: emptyMap())
        val merged = ReplayGainTags(
            trackGainDb = fromTxxx.trackGainDb ?: rva2TrackGain,
            trackPeak = fromTxxx.trackPeak,
            albumGainDb = fromTxxx.albumGainDb ?: rva2AlbumGain,
            albumPeak = fromTxxx.albumPeak,
        )
        return if (merged.isEmpty) null else merged
    }

    /** Reads ReplayGain tags from a local file's leading ID3v2 tag (bounded 32 MiB). */
    fun readTagsFromFile(path: String): ReplayGainTags? {
        if (path.isBlank()) return null
        return try {
            val file = File(path)
            if (!file.isFile || file.length() < ID3_HEADER_BYTES.toLong()) return null
            FileInputStream(file).use { input ->
                val headerBytes = ByteArray(ID3_HEADER_BYTES)
                if (!readFully(input, headerBytes)) return null
                val header = parseId3Header(headerBytes, 0) ?: return null
                val hasFooter = header.major == 4 && (header.flags and 0x10) != 0
                val total = ID3_HEADER_BYTES.toLong() + header.tagSize.toLong() +
                    if (hasFooter) 10L else 0L
                if (total <= ID3_HEADER_BYTES.toLong() || total > MAX_TAG_BYTES) return null
                if (total > file.length()) return null
                val tagBytes = ByteArray(total.toInt())
                headerBytes.copyInto(tagBytes, 0)
                val rest = ByteArray(total.toInt() - ID3_HEADER_BYTES)
                if (!readFully(input, rest)) return null
                rest.copyInto(tagBytes, ID3_HEADER_BYTES)
                parseReplayGainId3(tagBytes)
            }
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    // ---- ID3v2 writing ---------------------------------------------------

    /** Builds complete ID3v2.3 TXXX frames for every present ReplayGain field. */
    fun buildReplayGainFrames(tags: ReplayGainTags): List<ByteArray> =
        buildReplayGainFrames(tags, 3)

    private fun buildReplayGainFrames(tags: ReplayGainTags, version: Int): List<ByteArray> {
        val frames = ArrayList<ByteArray>(4)
        tags.trackGainDb?.takeIf { it.isFinite() }?.let {
            frames += buildTxxxFrame(TXXX_TRACK_GAIN, formatGainDb(it), version)
        }
        tags.trackPeak?.takeIf { it.isFinite() }?.let {
            frames += buildTxxxFrame(TXXX_TRACK_PEAK, formatPeak(it), version)
        }
        tags.albumGainDb?.takeIf { it.isFinite() }?.let {
            frames += buildTxxxFrame(TXXX_ALBUM_GAIN, formatGainDb(it), version)
        }
        tags.albumPeak?.takeIf { it.isFinite() }?.let {
            frames += buildTxxxFrame(TXXX_ALBUM_PEAK, formatPeak(it), version)
        }
        return frames
    }

    fun buildReplayGainTag(tags: ReplayGainTags, version: Int = 3): ByteArray {
        val normalizedVersion = if (version == 4) 4 else 3
        return buildId3Tag(buildReplayGainFrames(tags, normalizedVersion), normalizedVersion)
    }

    /**
     * Replaces ReplayGain frames in the leading ID3v2 tag of [id3Tag] while
     * preserving other frames and audio bytes, or prepends a new tag when none
     * exists. Passing null yields just the new tag bytes.
     */
    fun replaceOrPrependReplayGain(
        id3Tag: ByteArray?,
        tags: ReplayGainTags,
        version: Int = 3,
    ): ByteArray {
        val preferredVersion = if (version == 4) 4 else 3
        if (id3Tag == null || id3Tag.isEmpty()) {
            return rebuildId3Tag(null, tags, preferredVersion) ?: ByteArray(0)
        }
        val header = parseId3Header(id3Tag, 0)
        if (header != null) {
            val bodyEnd = ID3_HEADER_BYTES.toLong() + header.tagSize.toLong()
            val footerLen = if (header.major == 4 && (header.flags and 0x10) != 0) 10L else 0L
            val tagEnd = bodyEnd + footerLen
            if (bodyEnd <= id3Tag.size.toLong() && tagEnd <= id3Tag.size.toLong()) {
                val existingTag = id3Tag.copyOfRange(0, tagEnd.toInt())
                val audio = id3Tag.copyOfRange(tagEnd.toInt(), id3Tag.size)
                val newTag = if (header.major in 3..4) {
                    rebuildId3Tag(existingTag, tags, header.major)
                } else {
                    rebuildId3Tag(null, tags, preferredVersion)
                }
                return if (newTag == null) audio else concat(newTag, audio)
            }
        }
        val newTag = rebuildId3Tag(null, tags, preferredVersion)
        return if (newTag == null) id3Tag.copyOf() else concat(newTag, id3Tag)
    }

    /**
     * Writes ReplayGain tags into the leading ID3v2 tag of [path] atomically,
     * preserving non-ReplayGain frames and the audio payload.
     */
    fun writeTagsToFile(path: String, tags: ReplayGainTags): Boolean {
        if (path.isBlank()) return false
        val file = File(path)
        if (!file.isFile) return false
        var temp: File? = null
        return try {
            var existingTag: ByteArray? = null
            var audioStart = 0L
            if (file.length() >= ID3_HEADER_BYTES.toLong()) {
                FileInputStream(file).use { input ->
                    val headerBytes = ByteArray(ID3_HEADER_BYTES)
                    if (readFully(input, headerBytes)) {
                        val header = parseId3Header(headerBytes, 0)
                        if (header != null) {
                            val footerLen = if (header.major == 4 && (header.flags and 0x10) != 0) {
                                10
                            } else {
                                0
                            }
                            val total = ID3_HEADER_BYTES.toLong() + header.tagSize.toLong() + footerLen
                            if (total <= file.length() && total <= MAX_TAG_BYTES) {
                                val tagBytes = ByteArray(total.toInt())
                                headerBytes.copyInto(tagBytes, 0)
                                val rest = ByteArray(total.toInt() - ID3_HEADER_BYTES)
                                if (readFully(input, rest)) {
                                    rest.copyInto(tagBytes, ID3_HEADER_BYTES)
                                    existingTag = tagBytes
                                    audioStart = total
                                }
                            }
                        }
                    }
                }
            }
            val preferredVersion = existingTag?.let { parseId3Header(it, 0)?.major }
                ?.takeIf { it in 3..4 } ?: 3
            val newTag = rebuildId3Tag(existingTag, tags, preferredVersion)
            val parent = file.parentFile ?: File(".")
            val tmp = File.createTempFile(".${file.name}.", ".tmp", parent)
            temp = tmp
            FileOutputStream(tmp).use { out ->
                if (newTag != null && newTag.isNotEmpty()) out.write(newTag)
                FileInputStream(file).use { input ->
                    if (audioStart > 0L) input.channel.position(audioStart)
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        if (read > 0) out.write(buffer, 0, read)
                    }
                }
                out.flush()
                try {
                    out.fd.sync()
                } catch (_: Exception) {
                }
            }
            try {
                Files.move(
                    tmp.toPath(),
                    file.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(tmp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING)
            }
            temp = null
            true
        } catch (_: Exception) {
            temp?.delete()
            false
        } catch (_: OutOfMemoryError) {
            temp?.delete()
            false
        }
    }

    private fun rebuildId3Tag(
        existingTagBytes: ByteArray?,
        tags: ReplayGainTags,
        preferredVersion: Int,
    ): ByteArray? {
        var version = if (preferredVersion == 4) 4 else 3
        val frames = ArrayList<ByteArray>()
        if (existingTagBytes != null && existingTagBytes.isNotEmpty()) {
            val header = parseId3Header(existingTagBytes, 0)
            if (header != null && header.major in 3..4) {
                version = header.major
                scanId3Tag(existingTagBytes) { id, data, start, end, unsync ->
                    if (id.length != 4) return@scanId3Tag
                    if (id == "RVA2") return@scanId3Tag
                    val payload = extractPayload(data, start, end, unsync)
                    if (id == "TXXX") {
                        val decoded = decodeTxxx(payload)
                        if (decoded != null && isReplayGainDescription(decoded.first)) {
                            return@scanId3Tag
                        }
                    }
                    frames += buildFrame(id, payload, version)
                }
            }
        }
        frames += buildReplayGainFrames(tags, version)
        if (frames.isEmpty()) return null
        return buildId3Tag(frames, version)
    }

    private fun isReplayGainDescription(description: String): Boolean =
        description.trim().uppercase(Locale.US) in REPLAY_GAIN_KEYS

    private fun buildTxxxFrame(description: String, value: String, version: Int): ByteArray {
        val descBytes = description.toByteArray(Charsets.ISO_8859_1)
        val valueBytes = value.toByteArray(Charsets.ISO_8859_1)
        val payload = ByteArray(1 + descBytes.size + 1 + valueBytes.size)
        payload[0] = 0
        descBytes.copyInto(payload, 1)
        valueBytes.copyInto(payload, 1 + descBytes.size + 1)
        return buildFrame("TXXX", payload, version)
    }

    private fun buildFrame(id: String, payload: ByteArray, version: Int): ByteArray {
        val idBytes = id.toByteArray(Charsets.ISO_8859_1)
        val out = ByteArray(10 + payload.size)
        idBytes.copyInto(out, 0, 0, minOf(4, idBytes.size))
        if (version == 4) writeSyncsafe(out, 4, payload.size) else writeBe32(out, 4, payload.size)
        payload.copyInto(out, 10)
        return out
    }

    private fun buildId3Tag(frames: List<ByteArray>, version: Int): ByteArray {
        var bodySize = 0L
        for (frame in frames) bodySize += frame.size.toLong()
        val size = bodySize.coerceAtMost((MAX_TAG_BYTES - ID3_HEADER_BYTES).coerceAtMost(Int.MAX_VALUE.toLong())).toInt()
        val out = ByteArray(ID3_HEADER_BYTES + size)
        out[0] = 'I'.code.toByte()
        out[1] = 'D'.code.toByte()
        out[2] = '3'.code.toByte()
        out[3] = (if (version == 4) 4 else 3).toByte()
        out[4] = 0
        out[5] = 0
        writeSyncsafe(out, 6, size)
        var offset = ID3_HEADER_BYTES
        for (frame in frames) {
            if (offset + frame.size > out.size) break
            frame.copyInto(out, offset)
            offset += frame.size
        }
        return out
    }

    // ---- ID3v2 frame scanning -------------------------------------------

    private data class Id3Header(val major: Int, val flags: Int, val tagSize: Int)

    private data class Id3TagInfo(val major: Int, val header: Id3Header)

    private data class Rva2Info(val identification: String, val gainDb: Float)

    private fun parseId3Header(bytes: ByteArray, offset: Int): Id3Header? {
        if (offset < 0 || offset + ID3_HEADER_BYTES > bytes.size) return null
        if (bytes[offset] != 'I'.code.toByte() ||
            bytes[offset + 1] != 'D'.code.toByte() ||
            bytes[offset + 2] != '3'.code.toByte()
        ) {
            return null
        }
        val major = bytes[offset + 3].toInt() and 0xff
        val revision = bytes[offset + 4].toInt() and 0xff
        val flags = bytes[offset + 5].toInt() and 0xff
        if (major !in 2..4 || revision == 0xff) return null
        if (major == 2 && ((flags and 0x40) != 0 || (flags and 0x1f) != 0)) return null
        val tagSize = readSyncsafe(bytes, offset + 6) ?: return null
        return Id3Header(major, flags, tagSize)
    }

    private fun scanId3Tag(
        bytes: ByteArray,
        onFrame: (id: String, data: ByteArray, start: Int, end: Int, unsync: Boolean) -> Unit,
    ): Id3TagInfo? {
        val header = parseId3Header(bytes, 0) ?: return null
        val bodyEndLong = ID3_HEADER_BYTES.toLong() + header.tagSize.toLong()
        if (bodyEndLong > bytes.size.toLong()) return null
        var bodyStart = ID3_HEADER_BYTES
        val bodyEnd = bodyEndLong.toInt()
        if (header.major >= 3 && (header.flags and 0x40) != 0) {
            if (header.major == 4) {
                if (bodyStart + 4 > bodyEnd) return null
                val extSize = readSyncsafe(bytes, bodyStart) ?: return null
                if (extSize < 4 || bodyStart.toLong() + extSize.toLong() > bodyEnd.toLong()) {
                    return null
                }
                bodyStart += extSize
            } else {
                if (bodyStart + 4 > bodyEnd) return null
                val extSize = readBeInt(bytes, bodyStart) ?: return null
                if (extSize < 0) return null
                val skip = 4L + extSize.toLong()
                if (skip < 4L || bodyStart.toLong() + skip > bodyEnd.toLong()) return null
                bodyStart += skip.toInt()
            }
        }
        val tagUnsync = (header.flags and 0x80) != 0
        if (header.major <= 3 && tagUnsync) {
            val body = deunsynchronise(bytes.copyOfRange(bodyStart, bodyEnd))
            scanFrameList(body, 0, body.size, header.major, false, onFrame)
        } else {
            scanFrameList(bytes, bodyStart, bodyEnd, header.major, tagUnsync, onFrame)
        }
        return Id3TagInfo(header.major, header)
    }

    private fun scanFrameList(
        data: ByteArray,
        start: Int,
        end: Int,
        major: Int,
        tagUnsync: Boolean,
        onFrame: (id: String, data: ByteArray, start: Int, end: Int, unsync: Boolean) -> Unit,
    ) {
        val idLen = if (major == 2) 3 else 4
        val sizeLen = if (major == 2) 3 else 4
        val headerLen = idLen + sizeLen + if (major >= 3) 2 else 0
        var pos = start
        var frameCount = 0
        while (pos >= 0 && pos + headerLen <= end && frameCount < MAX_ID3_FRAMES) {
            frameCount++
            if (isPadding(data, pos, idLen)) break
            if (!isValidFrameId(data, pos, idLen)) break
            val id = String(data, pos, idLen, Charsets.ISO_8859_1)
            val sizePos = pos + idLen
            val frameSize = when (major) {
                2 -> ((data[sizePos].toInt() and 0xff) shl 16) or
                    ((data[sizePos + 1].toInt() and 0xff) shl 8) or
                    (data[sizePos + 2].toInt() and 0xff)
                3 -> readBeInt(data, sizePos) ?: break
                else -> readSyncsafe(data, sizePos) ?: break
            }
            if (frameSize <= 0) break
            val payloadStart = pos + headerLen
            val frameEndLong = payloadStart.toLong() + frameSize.toLong()
            if (frameEndLong > end.toLong()) break
            val frameEnd = frameEndLong.toInt()
            val flags2 = if (major >= 3) data[pos + idLen + sizeLen + 1].toInt() and 0xff else 0
            var skipFrame = false
            var payloadOffset = payloadStart
            var frameUnsync = tagUnsync
            if (major == 3) {
                if ((flags2 and 0x80) != 0 || (flags2 and 0x40) != 0) skipFrame = true
                if ((flags2 and 0x20) != 0) payloadOffset += 1
            } else if (major == 4) {
                if ((flags2 and 0x08) != 0 || (flags2 and 0x04) != 0) skipFrame = true
                if ((flags2 and 0x40) != 0) payloadOffset += 1
                if ((flags2 and 0x01) != 0) payloadOffset += 4
                if ((flags2 and 0x02) != 0) frameUnsync = true
            }
            pos = frameEnd
            if (skipFrame || payloadOffset >= frameEnd) continue
            onFrame(id, data, payloadOffset, frameEnd, frameUnsync)
        }
    }

    private fun extractPayload(
        data: ByteArray,
        start: Int,
        end: Int,
        unsync: Boolean,
    ): ByteArray {
        val raw = data.copyOfRange(start, end)
        return if (unsync) deunsynchronise(raw) else raw
    }

    private fun decodeTxxx(payload: ByteArray): Pair<String, String>? {
        if (payload.isEmpty()) return null
        val encoding = payload[0].toInt() and 0xff
        if (encoding !in 0..3) return null
        val wide = encoding == 1 || encoding == 2
        var i = 1
        var terminator = -1
        if (wide) {
            while (i + 1 < payload.size) {
                if (payload[i].toInt() == 0 && payload[i + 1].toInt() == 0) {
                    terminator = i
                    break
                }
                i += 2
            }
        } else {
            while (i < payload.size) {
                if (payload[i].toInt() == 0) {
                    terminator = i
                    break
                }
                i++
            }
        }
        if (terminator < 0) return null
        val descBytes = payload.copyOfRange(1, terminator)
        val valueStart = terminator + if (wide) 2 else 1
        if (valueStart > payload.size) return null
        val valueBytes = payload.copyOfRange(valueStart, payload.size)
        val descLittleEndian = utf16LittleEndian(descBytes)
        val description = decodeId3Text(descBytes, encoding, descLittleEndian)
            .trimEnd('\u0000')
            .trim()
        if (description.isEmpty()) return null
        val value = decodeId3Text(valueBytes, encoding, descLittleEndian)
            .trimEnd('\u0000')
            .trim()
        return description to value
    }

    private fun utf16LittleEndian(bytes: ByteArray): Boolean? {
        if (bytes.size < 2) return null
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        return when {
            b0 == 0xFF && b1 == 0xFE -> true
            b0 == 0xFE && b1 == 0xFF -> false
            else -> null
        }
    }

    private fun decodeId3Text(
        bytes: ByteArray,
        encoding: Int,
        fallbackLittleEndian: Boolean?,
    ): String = when (encoding) {
        0 -> String(bytes, Charsets.ISO_8859_1)
        1 -> {
            val bom = utf16LittleEndian(bytes)
            when (bom) {
                true -> String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
                false -> String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
                null -> when (fallbackLittleEndian) {
                    true -> String(bytes, Charsets.UTF_16LE)
                    false -> String(bytes, Charsets.UTF_16BE)
                    null -> String(bytes, Charsets.UTF_16)
                }
            }
        }
        2 -> String(bytes, Charsets.UTF_16BE)
        3 -> String(bytes, Charsets.UTF_8)
        else -> ""
    }

    private fun decodeRva2(payload: ByteArray): Rva2Info? {
        if (payload.isEmpty()) return null
        var terminator = -1
        for (i in payload.indices) {
            if (payload[i].toInt() == 0) {
                terminator = i
                break
            }
        }
        if (terminator < 0) return null
        val identification = String(payload, 0, terminator, Charsets.ISO_8859_1)
            .trim()
            .lowercase(Locale.US)
        var pos = terminator + 1
        var firstGain: Float? = null
        var masterGain: Float? = null
        while (pos + 6 <= payload.size) {
            val channel = payload[pos].toInt() and 0xff
            val gainRaw = ((payload[pos + 3].toInt() and 0xff) shl 8) or
                (payload[pos + 4].toInt() and 0xff)
            val gainSigned = if ((gainRaw and 0x8000) != 0) gainRaw - 0x10000 else gainRaw
            val gainDb = gainSigned / 512.0f
            if (firstGain == null) firstGain = gainDb
            if (channel == 1) masterGain = gainDb
            pos += 6
        }
        val gain = masterGain ?: firstGain ?: return null
        return Rva2Info(identification, gain)
    }

    private fun deunsynchronise(data: ByteArray): ByteArray {
        val out = java.io.ByteArrayOutputStream(data.size)
        var i = 0
        while (i < data.size) {
            val value = data[i].toInt() and 0xff
            out.write(value)
            if (value == 0xFF && i + 1 < data.size && (data[i + 1].toInt() and 0xff) == 0) {
                i += 2
            } else {
                i++
            }
        }
        return out.toByteArray()
    }

    private fun readSyncsafe(bytes: ByteArray, offset: Int): Int? {
        if (offset < 0 || offset + 4 > bytes.size) return null
        var value = 0
        for (i in 0 until 4) {
            val b = bytes[offset + i].toInt() and 0xff
            if ((b and 0x80) != 0) return null
            value = (value shl 7) or b
        }
        return if (value < 0) null else value
    }

    private fun readBeInt(bytes: ByteArray, offset: Int): Int? {
        if (offset < 0 || offset + 4 > bytes.size) return null
        val value = ((bytes[offset].toLong() and 0xffL) shl 24) or
            ((bytes[offset + 1].toLong() and 0xffL) shl 16) or
            ((bytes[offset + 2].toLong() and 0xffL) shl 8) or
            (bytes[offset + 3].toLong() and 0xffL)
        return if (value > Int.MAX_VALUE.toLong()) null else value.toInt()
    }

    private fun writeSyncsafe(bytes: ByteArray, offset: Int, value: Int) {
        val v = value.coerceAtLeast(0)
        bytes[offset] = ((v shr 21) and 0x7F).toByte()
        bytes[offset + 1] = ((v shr 14) and 0x7F).toByte()
        bytes[offset + 2] = ((v shr 7) and 0x7F).toByte()
        bytes[offset + 3] = (v and 0x7F).toByte()
    }

    private fun writeBe32(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = ((value shr 24) and 0xff).toByte()
        bytes[offset + 1] = ((value shr 16) and 0xff).toByte()
        bytes[offset + 2] = ((value shr 8) and 0xff).toByte()
        bytes[offset + 3] = (value and 0xff).toByte()
    }

    private fun isPadding(data: ByteArray, offset: Int, length: Int): Boolean {
        if (offset + length > data.size) return false
        for (i in 0 until length) {
            if (data[offset + i].toInt() != 0) return false
        }
        return true
    }

    private fun isValidFrameId(data: ByteArray, offset: Int, length: Int): Boolean {
        if (offset + length > data.size) return false
        for (i in 0 until length) {
            val b = data[offset + i].toInt() and 0xff
            val valid = b in 'A'.code..'Z'.code || b in '0'.code..'9'.code
            if (!valid) return false
        }
        return true
    }

    private fun readFully(input: InputStream, buffer: ByteArray): Boolean {
        var offset = 0
        while (offset < buffer.size) {
            val read = input.read(buffer, offset, buffer.size - offset)
            if (read < 0) return false
            if (read == 0) {
                val single = input.read()
                if (single < 0) return false
                buffer[offset++] = single.toByte()
            } else {
                offset += read
            }
        }
        return true
    }

    private fun concat(first: ByteArray, second: ByteArray): ByteArray {
        val out = ByteArray(first.size + second.size)
        first.copyInto(out, 0)
        second.copyInto(out, first.size)
        return out
    }

    // ---- Loudness analysis (BS.1770 / EBU R128) --------------------------

    private class Biquad(
        private val b0: Double,
        private val b1: Double,
        private val b2: Double,
        private val a1: Double,
        private val a2: Double,
    ) {
        private var z1 = 0.0
        private var z2 = 0.0

        fun reset() {
            z1 = 0.0
            z2 = 0.0
        }

        fun process(x: Double): Double {
            val y = b0 * x + z1
            z1 = b1 * x - a1 * y + z2
            z2 = b2 * x - a2 * y
            return y
        }
    }

    private class KWeighting(sampleRate: Double) {
        private val preFilter: Biquad
        private val rlbHighPass: Biquad

        init {
            val shelfF0 = 1681.974450955533
            val shelfGainDb = 3.999843853973347
            val shelfQ = 0.7071752369554196
            var k = tan(PI * shelfF0 / sampleRate)
            val vh = 10.0.pow(shelfGainDb / 20.0)
            val vb = vh.pow(0.4996667741545416)
            var a0 = 1.0 + k / shelfQ + k * k
            preFilter = Biquad(
                (vh + vb * k / shelfQ + k * k) / a0,
                2.0 * (k * k - vh) / a0,
                (vh - vb * k / shelfQ + k * k) / a0,
                2.0 * (k * k - 1.0) / a0,
                (1.0 - k / shelfQ + k * k) / a0,
            )

            val passF0 = 38.13547087602444
            val passQ = 0.5003270373238773
            k = tan(PI * passF0 / sampleRate)
            a0 = 1.0 + k / passQ + k * k
            rlbHighPass = Biquad(
                1.0,
                -2.0,
                1.0,
                2.0 * (k * k - 1.0) / a0,
                (1.0 - k / passQ + k * k) / a0,
            )
        }

        fun reset() {
            preFilter.reset()
            rlbHighPass.reset()
        }

        fun process(x: Double): Double = rlbHighPass.process(preFilter.process(x))
    }

    private fun blockWindow(sampleRate: Int): Pair<Int, Int>? {
        if (sampleRate <= 0) return null
        val hopLong = (sampleRate.toLong() * 100L + 500L) / 1000L
        if (hopLong <= 0L || hopLong > Int.MAX_VALUE.toLong() / 4L) return null
        val hop = hopLong.toInt()
        return Pair(hop * 4, hop)
    }

    private fun channelWeights(channels: Int): DoubleArray = when (channels) {
        0 -> DoubleArray(0)
        1 -> doubleArrayOf(1.0)
        2 -> doubleArrayOf(1.0, 1.0)
        3 -> doubleArrayOf(1.0, 1.0, 1.0)
        4 -> doubleArrayOf(1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT)
        5 -> doubleArrayOf(1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT)
        else -> DoubleArray(channels) { 1.0 }.also {
            it[3] = 0.0
            it[4] = SURROUND_WEIGHT
            it[5] = SURROUND_WEIGHT
        }
    }

    private fun windowBlockPowers(
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        windowFrames: Int,
        hopFrames: Int,
    ): DoubleArray {
        if (channels <= 0 || sampleRate <= 0 || windowFrames <= 0 || hopFrames <= 0) {
            return DoubleArray(0)
        }
        val frames = samples.size / channels
        if (frames < windowFrames) return DoubleArray(0)
        val blockCount = (frames - windowFrames) / hopFrames + 1
        val powers = DoubleArray(blockCount)
        val weights = channelWeights(channels)
        val filter = KWeighting(sampleRate.toDouble())
        for (channel in 0 until channels) {
            val weight = weights[channel]
            if (weight == 0.0) continue
            filter.reset()
            val ring = DoubleArray(windowFrames)
            var ringPos = 0
            var windowSum = 0.0
            var block = 0
            for (frame in 0 until frames) {
                val raw = samples[frame * channels + channel]
                val input = if (raw.isFinite()) raw.toDouble() else 0.0
                val weighted = filter.process(input)
                val squared = weighted * weighted
                windowSum += squared - ring[ringPos]
                ring[ringPos] = squared
                ringPos++
                if (ringPos == windowFrames) ringPos = 0
                if (frame + 1 >= windowFrames) {
                    val start = frame + 1 - windowFrames
                    if (start == block * hopFrames) {
                        powers[block] += weight * windowSum / windowFrames.toDouble()
                        block++
                        if (block == blockCount) break
                    }
                }
            }
        }
        return powers
    }

    private fun blockLoudness(power: Double): Double? {
        if (!(power > 0.0) || !power.isFinite()) return null
        return LOUDNESS_OFFSET + 10.0 * log10(power)
    }

    /**
     * ITU-R BS.1770 integrated loudness in LUFS, or null for under 400 ms of
     * audio, silence, or invalid parameters.
     */
    fun integratedLufs(samples: FloatArray, channels: Int, sampleRate: Int): Float? {
        if (channels <= 0 || sampleRate <= 0) return null
        val windowInfo = blockWindow(sampleRate) ?: return null
        val powers = windowBlockPowers(
            samples,
            channels,
            sampleRate,
            windowInfo.first,
            windowInfo.second,
        )
        if (powers.isEmpty()) return null

        var gatedSum = 0.0
        var gatedCount = 0
        for (power in powers) {
            val loudness = blockLoudness(power) ?: continue
            if (loudness > ABSOLUTE_GATE_LUFS) {
                gatedSum += power
                gatedCount++
            }
        }
        if (gatedCount == 0) return null
        val absoluteMean = gatedSum / gatedCount.toDouble()
        val relativeGate = (blockLoudness(absoluteMean) ?: return null) + RELATIVE_GATE_LU
        var finalSum = 0.0
        var finalCount = 0
        for (power in powers) {
            val loudness = blockLoudness(power) ?: continue
            if (loudness > ABSOLUTE_GATE_LUFS && loudness > relativeGate) {
                finalSum += power
                finalCount++
            }
        }
        if (finalCount == 0) return null
        return (blockLoudness(finalSum / finalCount.toDouble()) ?: return null).toFloat()
    }

    /** Loudness gain in dB to reach [targetLufs], clamped to ±24 dB. */
    fun replayGainDb(lufs: Float, targetLufs: Float): Float {
        if (!lufs.isFinite() || !targetLufs.isFinite()) return 0f
        return (targetLufs - lufs).coerceIn(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
    }

    /** Converts dB gain to a linear multiplier, clamped to ±24 dB. */
    fun gainLinear(db: Float): Float {
        if (!db.isFinite()) return 1f
        val clamped = db.coerceIn(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
        return 10.0.pow(clamped / 20.0).toFloat()
    }

    fun peakDbfs(samples: FloatArray): Float {
        var peak = 0f
        for (sample in samples) {
            if (!sample.isFinite()) continue
            val magnitude = kotlin.math.abs(sample)
            if (magnitude > peak) peak = magnitude
        }
        if (peak <= 0f) return PEAK_FLOOR_DBFS
        return kotlin.math.max(20f * log10(peak.toDouble()).toFloat(), PEAK_FLOOR_DBFS)
    }

    fun analyzeSamples(
        samples: FloatArray,
        channels: Int,
        sampleRate: Int,
        targetLufs: Float = DEFAULT_TARGET_LUFS,
    ): LoudnessReport {
        val integrated = integratedLufs(samples, channels, sampleRate)
        val peakDb = peakDbfs(samples)
        return LoudnessReport(
            integratedLufs = integrated,
            peakDbfs = peakDb,
            trackGainDb = integrated?.let { replayGainDb(it, targetLufs) },
            ebuGainDb = integrated?.let { replayGainDb(it, EBU_R128_TARGET_LUFS) },
        )
    }

    /** Decodes a WAV payload through [OfflineAudioEditor] and analyzes its loudness. */
    fun analyzeWav(bytes: ByteArray, targetLufs: Float = DEFAULT_TARGET_LUFS): LoudnessReport? {
        if (bytes.isEmpty() || bytes.size.toLong() > MAX_ANALYSIS_BYTES) return null
        val decoded = try {
            OfflineAudioEditor.decodeWav(bytes)
        } catch (_: Exception) {
            return null
        }
        if (decoded.channels <= 0 || decoded.sampleRate <= 0) return null
        return analyzeSamples(decoded.samples, decoded.channels, decoded.sampleRate, targetLufs)
    }
}

// Top-level aliases matching the rest of the data package's style.
fun parseGainDb(text: String?): Float? = ReplayGain.parseGainDb(text)

fun formatGainDb(db: Float): String = ReplayGain.formatGainDb(db)

fun parsePeak(text: String?): Float? = ReplayGain.parsePeak(text)

fun formatPeak(peak: Float): String = ReplayGain.formatPeak(peak)

fun parseReplayGainFromTxxx(frames: Map<String, String>): ReplayGainTags =
    ReplayGain.parseReplayGainFromTxxx(frames)

fun parseReplayGainId3(id3Bytes: ByteArray): ReplayGainTags? =
    ReplayGain.parseReplayGainId3(id3Bytes)

fun buildReplayGainFrames(tags: ReplayGainTags): List<ByteArray> =
    ReplayGain.buildReplayGainFrames(tags)

fun buildReplayGainTag(tags: ReplayGainTags, version: Int = 3): ByteArray =
    ReplayGain.buildReplayGainTag(tags, version)

fun replaceOrPrependReplayGain(
    id3Tag: ByteArray?,
    tags: ReplayGainTags,
    version: Int = 3,
): ByteArray = ReplayGain.replaceOrPrependReplayGain(id3Tag, tags, version)

fun readTagsFromFile(path: String): ReplayGainTags? = ReplayGain.readTagsFromFile(path)

fun writeTagsToFile(path: String, tags: ReplayGainTags): Boolean =
    ReplayGain.writeTagsToFile(path, tags)

fun integratedLufs(samples: FloatArray, channels: Int, sampleRate: Int): Float? =
    ReplayGain.integratedLufs(samples, channels, sampleRate)

fun replayGainDb(lufs: Float, targetLufs: Float): Float =
    ReplayGain.replayGainDb(lufs, targetLufs)

fun gainLinear(db: Float): Float = ReplayGain.gainLinear(db)

fun peakDbfs(samples: FloatArray): Float = ReplayGain.peakDbfs(samples)

fun analyzeSamples(
    samples: FloatArray,
    channels: Int,
    sampleRate: Int,
    targetLufs: Float = ReplayGain.DEFAULT_TARGET_LUFS,
): LoudnessReport = ReplayGain.analyzeSamples(samples, channels, sampleRate, targetLufs)

fun analyzeWav(
    bytes: ByteArray,
    targetLufs: Float = ReplayGain.DEFAULT_TARGET_LUFS,
): LoudnessReport? = ReplayGain.analyzeWav(bytes, targetLufs)
