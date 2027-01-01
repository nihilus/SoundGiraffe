package com.soundgiraffe.app.data

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.InputStream

private const val MAX_ID3_FILE_BYTES = 32 * 1024 * 1024
private const val MAX_SIDECAR_LYRICS_BYTES = 1024 * 1024
private const val ID3_HEADER_BYTES = 10

/** Reads embedded ID3v2 USLT/ULT lyrics from [path], or null when none are present. */
fun readEmbeddedLyrics(path: String): String? {
    if (path.isBlank()) return null
    val file = File(path)
    if (!file.isFile || file.length() <= 0L || file.length() > MAX_ID3_FILE_BYTES) return null
    val bytes = readFileBounded(file, MAX_ID3_FILE_BYTES) ?: return null
    return parseEmbeddedLyrics(bytes)
}

/** True when [path] starts with an ID3v2 tag containing an APIC/PIC picture frame. */
fun hasEmbeddedPicture(path: String): Boolean {
    if (path.isBlank()) return false
    val file = File(path)
    if (!file.isFile || file.length() <= 0L || file.length() > MAX_ID3_FILE_BYTES) return false
    val bytes = readFileBounded(file, MAX_ID3_FILE_BYTES) ?: return false
    return scanId3v2(bytes)?.hasPicture == true
}

/** Reads a same-directory `<stem>.lrc` sidecar for [path], stripping a UTF BOM. */
fun readSidecarLyrics(path: String): String? {
    if (path.isBlank()) return null
    val audioFile = File(path)
    val parent = audioFile.parentFile ?: return null
    val name = audioFile.name
    val dot = name.lastIndexOf('.')
    val stem = if (dot > 0) name.substring(0, dot) else name
    if (stem.isEmpty()) return null
    val candidates = listOf(File(parent, "$stem.lrc"), File(parent, "$stem.LRC"))
    for (candidate in candidates) {
        if (!candidate.isFile) continue
        val length = candidate.length()
        if (length <= 0L || length > MAX_SIDECAR_LYRICS_BYTES) return null
        val bytes = readFileBounded(candidate, MAX_SIDECAR_LYRICS_BYTES) ?: continue
        val text = decodeBomText(bytes).removePrefix("\uFEFF").trim()
        if (text.isNotEmpty()) return text
    }
    return null
}

internal fun parseEmbeddedLyrics(bytes: ByteArray): String? = scanId3v2(bytes)?.lyrics

private data class Id3ScanResult(val lyrics: String?, val hasPicture: Boolean)

private fun scanId3v2(bytes: ByteArray): Id3ScanResult? {
    if (bytes.size < ID3_HEADER_BYTES) return null
    if (bytes[0] != 'I'.code.toByte() ||
        bytes[1] != 'D'.code.toByte() ||
        bytes[2] != '3'.code.toByte()
    ) {
        return null
    }
    val major = bytes[3].toInt() and 0xff
    val revision = bytes[4].toInt() and 0xff
    val flags = bytes[5].toInt() and 0xff
    if (major !in 2..4 || revision == 0xff) return null
    if (major == 2 && (flags and 0x40) != 0) return null
    if (major == 2 && (flags and 0x1f) != 0) return null

    val tagSize = syncsafeInt(bytes, 6) ?: return null
    val bodyStartLong = ID3_HEADER_BYTES.toLong()
    val bodyEndLong = bodyStartLong + tagSize
    if (bodyEndLong > bytes.size.toLong()) return null
    var bodyStart = bodyStartLong.toInt()
    val bodyEnd = bodyEndLong.toInt()

    if (major >= 3 && (flags and 0x40) != 0) {
        if (bodyStart + 4 > bodyEnd) return null
        val extSize = if (major == 4) {
            syncsafeInt(bytes, bodyStart) ?: return null
        } else {
            beInt(bytes, bodyStart) ?: return null
        }
        if (extSize < 0) return null
        val skip = if (major == 4) extSize else 4 + extSize
        if (skip < 4 || bodyStart.toLong() + skip > bodyEnd.toLong()) return null
        bodyStart += skip
    }

    val tagUnsync = (flags and 0x80) != 0
    var result = if (major <= 3 && tagUnsync) {
        val body = deunsynchronise(bytes.copyOfRange(bodyStart, bodyEnd))
        scanFrames(body, 0, body.size, major, tagUnsync = false)
    } else {
        scanFrames(bytes, bodyStart, bodyEnd, major, tagUnsync)
    }
    if (result == null || (result.lyrics == null && !result.hasPicture)) {
        val fallback = if (major == 4 && tagUnsync) {
            val body = deunsynchronise(bytes.copyOfRange(bodyStart, bodyEnd))
            scanFrames(body, 0, body.size, major, tagUnsync = false)
        } else {
            scanFrames(bytes, bodyStart, bodyEnd, major, tagUnsync)
        }
        if (fallback != null) {
            result = Id3ScanResult(
                lyrics = result?.lyrics ?: fallback.lyrics,
                hasPicture = (result?.hasPicture ?: false) || fallback.hasPicture,
            )
        }
    }
    return result
}

private fun scanFrames(
    data: ByteArray,
    start: Int,
    end: Int,
    major: Int,
    tagUnsync: Boolean,
): Id3ScanResult? {
    val idLen = if (major == 2) 3 else 4
    val sizeLen = if (major == 2) 3 else 4
    val headerLen = idLen + sizeLen + if (major >= 3) 2 else 0
    var pos = start
    var lyrics: String? = null
    var hasPicture = false
    var frameCount = 0
    while (pos >= 0 && pos + headerLen <= end && frameCount < 4096) {
        frameCount++
        if (isPadding(data, pos, idLen)) break
        if (!isValidFrameId(data, pos, idLen)) break
        val id = String(data, pos, idLen, Charsets.ISO_8859_1)
        val sizePos = pos + idLen
        val frameSize = when (major) {
            2 -> ((data[sizePos].toInt() and 0xff) shl 16) or
                ((data[sizePos + 1].toInt() and 0xff) shl 8) or
                (data[sizePos + 2].toInt() and 0xff)
            3 -> beInt(data, sizePos) ?: break
            else -> syncsafeInt(data, sizePos) ?: break
        }
        if (frameSize <= 0) break
        val payloadStart = pos + headerLen
        val frameEndLong = payloadStart.toLong() + frameSize.toLong()
        if (frameEndLong > end.toLong()) break
        val frameEnd = frameEndLong.toInt()
        val flags1 = if (major >= 3) data[pos + idLen + sizeLen].toInt() and 0xff else 0
        val flags2 = if (major >= 3) data[pos + idLen + sizeLen + 1].toInt() and 0xff else 0
        pos = frameEnd

        var skipFrame = false
        var payloadOffset = payloadStart
        var frameUnsync = tagUnsync
        if (major == 3) {
            if ((flags2 and 0x80) != 0 || (flags2 and 0x40) != 0) skipFrame = true
            if ((flags2 and 0x20) != 0) payloadOffset += 1
        } else if (major == 4) {
            if ((flags2 and 0x08) != 0 || (flags2 and 0x04) != 0) {
                skipFrame = true
            }
            if ((flags2 and 0x40) != 0) payloadOffset += 1
            if ((flags2 and 0x01) != 0) payloadOffset += 4
            if ((flags2 and 0x02) != 0) frameUnsync = true
        }
        if (skipFrame || payloadOffset > frameEnd) continue

        var payload = data.copyOfRange(payloadOffset, frameEnd)
        if (frameUnsync) payload = deunsynchronise(payload)

        if (id == "USLT" || id == "ULT") {
            val text = decodeUslt(payload)
            if (!text.isNullOrBlank() && lyrics == null) {
                lyrics = text
            }
        } else if (id == "APIC" || id == "PIC") {
            if (looksLikePictureFrame(id, payload)) hasPicture = true
        }
    }
    if (lyrics == null && !hasPicture) return null
    return Id3ScanResult(lyrics = lyrics, hasPicture = hasPicture)
}

private fun decodeUslt(payload: ByteArray): String? {
    if (payload.size < 4) return null
    val encoding = payload[0].toInt() and 0xff
    if (encoding !in 0..3) return null
    val textStart = skipDescriptor(payload, encoding) ?: return null
    if (textStart >= payload.size) return null
    val rawText = payload.copyOfRange(textStart, payload.size)
    val text = when (encoding) {
        0 -> String(rawText, Charsets.ISO_8859_1)
        1 -> decodeUtf16WithBom(rawText, detectFrameUtf16LittleEndian(payload))
        2 -> String(stripUtf16Bom(rawText), Charsets.UTF_16BE)
        3 -> String(rawText, Charsets.UTF_8)
        else -> return null
    }
    val cleaned = text
        .removePrefix("\uFEFF")
        .trimEnd('\u0000')
        .trim()
    return cleaned.ifEmpty { null }
}

private fun skipDescriptor(payload: ByteArray, encoding: Int): Int? {
    val start = 4
    if (start >= payload.size) return null
    if (encoding == 1 || encoding == 2) {
        var i = start
        while (i + 1 < payload.size) {
            if (payload[i].toInt() == 0 && payload[i + 1].toInt() == 0) return i + 2
            i += 2
        }
        return null
    }
    var i = start
    while (i < payload.size) {
        if (payload[i].toInt() == 0) return i + 1
        i++
    }
    return null
}

private fun detectFrameUtf16LittleEndian(payload: ByteArray): Boolean? {
    if (payload.size < 6) return null
    val b0 = payload[4].toInt() and 0xff
    val b1 = payload[5].toInt() and 0xff
    return when {
        b0 == 0xFF && b1 == 0xFE -> true
        b0 == 0xFE && b1 == 0xFF -> false
        else -> null
    }
}

private fun decodeUtf16WithBom(bytes: ByteArray, frameLittleEndian: Boolean?): String {
    if (bytes.size >= 2) {
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if (b0 == 0xFF && b1 == 0xFE) {
            return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
        }
        if (b0 == 0xFE && b1 == 0xFF) {
            return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
        }
    }
    return when (frameLittleEndian) {
        true -> String(bytes, Charsets.UTF_16LE)
        false -> String(bytes, Charsets.UTF_16BE)
        null -> String(bytes, Charsets.UTF_16)
    }
}

private fun stripUtf16Bom(bytes: ByteArray): ByteArray {
    if (bytes.size >= 2) {
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if ((b0 == 0xFF && b1 == 0xFE) || (b0 == 0xFE && b1 == 0xFF)) {
            return bytes.copyOfRange(2, bytes.size)
        }
    }
    return bytes
}

private fun looksLikePictureFrame(id: String, payload: ByteArray): Boolean {
    if (payload.size < 5) return false
    val encoding = payload[0].toInt() and 0xff
    if (encoding !in 0..3) return false
    var pos: Int
    if (id == "APIC") {
        var nul = -1
        var i = 1
        while (i < payload.size) {
            if (payload[i].toInt() == 0) {
                nul = i
                break
            }
            i++
        }
        if (nul < 0) return false
        pos = nul + 1
    } else {
        pos = 4
    }
    if (pos >= payload.size) return false
    pos += 1
    if (pos > payload.size) return false
    if (encoding == 1 || encoding == 2) {
        while (pos + 1 < payload.size) {
            if (payload[pos].toInt() == 0 && payload[pos + 1].toInt() == 0) {
                pos += 2
                return pos < payload.size
            }
            pos += 2
        }
        return false
    }
    while (pos < payload.size) {
        if (payload[pos].toInt() == 0) {
            pos += 1
            return pos < payload.size
        }
        pos++
    }
    return false
}

private fun deunsynchronise(data: ByteArray): ByteArray {
    val out = ByteArrayOutputStream(data.size)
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

private fun syncsafeInt(bytes: ByteArray, offset: Int): Int? {
    if (offset < 0 || offset + 4 > bytes.size) return null
    var value = 0
    for (i in 0 until 4) {
        val b = bytes[offset + i].toInt() and 0xff
        if ((b and 0x80) != 0) return null
        value = (value shl 7) or b
    }
    return if (value < 0) null else value
}

private fun beInt(bytes: ByteArray, offset: Int): Int? {
    if (offset < 0 || offset + 4 > bytes.size) return null
    val value = ((bytes[offset].toLong() and 0xffL) shl 24) or
        ((bytes[offset + 1].toLong() and 0xffL) shl 16) or
        ((bytes[offset + 2].toLong() and 0xffL) shl 8) or
        (bytes[offset + 3].toLong() and 0xffL)
    return if (value > Int.MAX_VALUE.toLong()) null else value.toInt()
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

private fun readFileBounded(file: File, maxBytes: Int): ByteArray? = try {
    if (file.length() > maxBytes) {
        null
    } else {
        FileInputStream(file).use { readBounded(it, maxBytes) }
    }
} catch (_: Exception) {
    null
}

private fun readBounded(stream: InputStream, maxBytes: Int): ByteArray? = try {
    stream.use { input ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(8192)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > maxBytes) return@use null
            out.write(buffer, 0, read)
        }
        out.toByteArray()
    }
} catch (_: Exception) {
    null
}

private fun decodeBomText(bytes: ByteArray): String {
    if (bytes.size >= 3 &&
        (bytes[0].toInt() and 0xff) == 0xEF &&
        (bytes[1].toInt() and 0xff) == 0xBB &&
        (bytes[2].toInt() and 0xff) == 0xBF
    ) {
        return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
    }
    if (bytes.size >= 2) {
        val b0 = bytes[0].toInt() and 0xff
        val b1 = bytes[1].toInt() and 0xff
        if (b0 == 0xFF && b1 == 0xFE) return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
        if (b0 == 0xFE && b1 == 0xFF) return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
    }
    return String(bytes, Charsets.UTF_8)
}
