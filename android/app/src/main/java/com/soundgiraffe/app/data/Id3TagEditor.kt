package com.soundgiraffe.app.data

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

private const val MAX_ID3_EDIT_BYTES = 32 * 1024 * 1024
private const val MAX_ID3_FRAME_COUNT = 4096

data class EditableTags(
    val title: String? = null,
    val artist: String? = null,
    val album: String? = null,
    val albumArtist: String? = null,
    val genre: String? = null,
    val year: Int? = null,
    val track: Int? = null,
    val disc: Int? = null,
    val comment: String? = null,
    val lyrics: String? = null,
    val rating: Int? = null,
)

object Id3TagEditor {
    fun readTag(bytes: ByteArray): EditableTags {
        if (bytes.size < 10 || bytes.size > MAX_ID3_EDIT_BYTES) return EditableTags()
        if (!hasId3Prefix(bytes)) return EditableTags()
        val major = bytes[3].toInt() and 0xff
        val revision = bytes[4].toInt() and 0xff
        val flags = bytes[5].toInt() and 0xff
        if (major !in 2..4 || revision == 0xff) return EditableTags()
        if (major == 2 && (flags and 0x40) != 0) return EditableTags()
        if (major == 2 && (flags and 0x1f) != 0) return EditableTags()

        val tagSize = syncsafeInt(bytes, 6) ?: return EditableTags()
        if (tagSize > MAX_ID3_EDIT_BYTES) return EditableTags()
        val bodyStartLong = 10L
        val bodyEndLong = bodyStartLong + tagSize.toLong()
        if (bodyEndLong > bytes.size.toLong()) return EditableTags()
        var bodyStart = bodyStartLong.toInt()
        var bodyEnd = bodyEndLong.toInt()

        if (flags and 0x10 != 0 && major >= 4) {
            if (bodyEnd - 10 < bodyStart) return EditableTags()
            bodyEnd -= 10
        }
        if (major >= 3 && (flags and 0x40) != 0) {
            if (bodyStart + 4 > bodyEnd) return EditableTags()
            val extSize = if (major == 4) {
                syncsafeInt(bytes, bodyStart) ?: return EditableTags()
            } else {
                beInt(bytes, bodyStart) ?: return EditableTags()
            }
            if (extSize < 0) return EditableTags()
            val skip = if (major == 4) extSize.toLong() else 4L + extSize.toLong()
            if (skip < 4L) return EditableTags()
            val next = bodyStart.toLong() + skip
            if (next > bodyEnd.toLong()) return EditableTags()
            bodyStart = next.toInt()
        }

        val tagUnsync = (flags and 0x80) != 0
        val primary = if (major <= 3 && tagUnsync) {
            val body = deunsynchronise(bytes.copyOfRange(bodyStart, bodyEnd))
            parseFrames(body, 0, body.size, major, tagUnsync = false)
        } else {
            parseFrames(bytes, bodyStart, bodyEnd, major, tagUnsync)
        }
        if (primary != null) return primary
        if (major == 4 && tagUnsync) {
            val body = deunsynchronise(bytes.copyOfRange(bodyStart, bodyEnd))
            parseFrames(body, 0, body.size, major, tagUnsync = false)?.let { return it }
        }
        return EditableTags()
    }

    fun buildTag(edits: EditableTags, version: Int = 3): ByteArray {
        require(version == 3 || version == 4) { "unsupported ID3v2 version: $version" }
        val body = ByteArrayOutputStream()
        fun addText(id: String, value: String?) {
            val text = value?.takeIf { it.isNotEmpty() } ?: return
            body.write(textFrame(id, text, version))
        }

        addText("TIT2", edits.title)
        addText("TPE1", edits.artist)
        addText("TALB", edits.album)
        addText("TPE2", edits.albumArtist)
        addText("TCON", edits.genre)
        addText(if (version >= 4) "TDRC" else "TYER", edits.year?.toString())
        addText("TRCK", edits.track?.toString())
        addText("TPOS", edits.disc?.toString())
        edits.comment?.takeIf { it.isNotEmpty() }?.let { body.write(describedFrame("COMM", it, version)) }
        edits.lyrics?.takeIf { it.isNotEmpty() }?.let { body.write(describedFrame("USLT", it, version)) }
        val rating = edits.rating
        if (rating != null && rating in 1..5) {
            body.write(popmFrame(rating, version))
        }

        val frames = body.toByteArray()
        require(frames.size <= 0x0FFFFFFF) { "ID3v2 tag too large" }
        val out = ByteArrayOutputStream(10 + frames.size)
        out.write('I'.code)
        out.write('D'.code)
        out.write('3'.code)
        out.write(version)
        out.write(0)
        out.write(0)
        out.write(synchsafe(frames.size))
        out.write(frames)
        return out.toByteArray()
    }

    fun writeTagsToFile(path: String, edits: EditableTags): Result<Unit> {
        if (path.isBlank()) return Result.failure(IllegalArgumentException("empty path"))
        val file = File(path)
        if (!file.isFile) return Result.failure(IOException("not a file: $path"))
        val length = file.length()
        if (length > MAX_ID3_EDIT_BYTES) {
            return Result.failure(IOException("file exceeds $MAX_ID3_EDIT_BYTES bytes: $path"))
        }
        val original = readFileBounded(file) ?: return Result.failure(IOException("could not read file: $path"))
        val builtTag = try {
            buildTag(edits)
        } catch (e: Exception) {
            return Result.failure(e)
        }
        val audio = try {
            stripLeadingId3v2(original)
        } catch (e: IOException) {
            return Result.failure(e)
        }
        if (builtTag.size.toLong() + audio.size.toLong() > MAX_ID3_EDIT_BYTES.toLong()) {
            return Result.failure(IOException("resulting file would exceed $MAX_ID3_EDIT_BYTES bytes"))
        }
        val output = ByteArray(builtTag.size + audio.size)
        System.arraycopy(builtTag, 0, output, 0, builtTag.size)
        System.arraycopy(audio, 0, output, builtTag.size, audio.size)

        val parent = file.absoluteFile.parentFile
            ?: return Result.failure(IOException("file has no parent directory: $path"))
        if (!parent.isDirectory) {
            return Result.failure(IOException("parent directory does not exist: ${parent.path}"))
        }
        var temp: File? = null
        return try {
            temp = File.createTempFile(".${file.name}.", ".tmp", parent)
            FileOutputStream(temp).use { out ->
                out.write(output)
                out.fd.sync()
            }
            try {
                Files.move(
                    temp.toPath(),
                    file.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(temp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING)
            }
            Result.success(Unit)
        } catch (e: Exception) {
            try {
                temp?.delete()
            } catch (_: Exception) {
            }
            Result.failure(e)
        }
    }

    fun synchsafe(n: Int): ByteArray {
        require(n in 0..0x0FFFFFFF) { "value out of syncsafe range: $n" }
        return byteArrayOf(
            ((n ushr 21) and 0x7f).toByte(),
            ((n ushr 14) and 0x7f).toByte(),
            ((n ushr 7) and 0x7f).toByte(),
            (n and 0x7f).toByte(),
        )
    }

    fun frame(id: String, payload: ByteArray, version: Int): ByteArray {
        require(version == 3 || version == 4) { "unsupported ID3v2 version: $version" }
        require(id.length == 4 && id.all { it in 'A'..'Z' || it in '0'..'9' }) {
            "invalid ID3v2 frame id: $id"
        }
        val out = ByteArrayOutputStream(10 + payload.size)
        out.write(id.toByteArray(Charsets.ISO_8859_1))
        if (version == 3) {
            out.write((payload.size ushr 24) and 0xff)
            out.write((payload.size ushr 16) and 0xff)
            out.write((payload.size ushr 8) and 0xff)
            out.write(payload.size and 0xff)
        } else {
            out.write(synchsafe(payload.size))
        }
        out.write(0)
        out.write(0)
        out.write(payload)
        return out.toByteArray()
    }

    private class ParsedFields {
        var title: String? = null
        var artist: String? = null
        var album: String? = null
        var albumArtist: String? = null
        var genre: String? = null
        var year: Int? = null
        var track: Int? = null
        var disc: Int? = null
        var comment: String? = null
        var lyrics: String? = null
        var rating: Int? = null

        fun toEditable(): EditableTags = EditableTags(
            title = title,
            artist = artist,
            album = album,
            albumArtist = albumArtist,
            genre = genre,
            year = year,
            track = track,
            disc = disc,
            comment = comment,
            lyrics = lyrics,
            rating = rating,
        )
    }

    private fun parseFrames(
        data: ByteArray,
        start: Int,
        end: Int,
        major: Int,
        tagUnsync: Boolean,
    ): EditableTags? {
        val idLen = if (major == 2) 3 else 4
        val sizeLen = if (major == 2) 3 else 4
        val headerLen = idLen + sizeLen + if (major >= 3) 2 else 0
        val fields = ParsedFields()
        var recognized = false
        var pos = start
        var frameCount = 0
        while (pos >= 0 && pos + headerLen <= end && frameCount < MAX_ID3_FRAME_COUNT) {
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
            val flags2 = if (major >= 3) data[pos + idLen + sizeLen + 1].toInt() and 0xff else 0
            pos = frameEnd

            var skipFrame = false
            var payloadOffset = payloadStart
            var frameUnsync = major == 4 && tagUnsync
            if (major == 3) {
                if ((flags2 and 0x80) != 0 || (flags2 and 0x40) != 0) skipFrame = true
                if ((flags2 and 0x20) != 0) payloadOffset += 1
            } else if (major == 4) {
                if ((flags2 and 0x08) != 0 || (flags2 and 0x04) != 0) skipFrame = true
                if ((flags2 and 0x40) != 0) payloadOffset += 1
                if ((flags2 and 0x01) != 0) payloadOffset += 4
                if ((flags2 and 0x02) != 0) frameUnsync = true
            }
            if (skipFrame || payloadOffset > frameEnd) continue

            var payload = data.copyOfRange(payloadOffset, frameEnd)
            if (frameUnsync) payload = deunsynchronise(payload)
            if (payload.isEmpty()) continue
            if (applyFrame(fields, id, payload)) recognized = true
        }
        return if (recognized) fields.toEditable() else null
    }

    private fun applyFrame(fields: ParsedFields, id: String, payload: ByteArray): Boolean {
        return when (id) {
            "TIT2", "TT2" -> applyText(payload) { fields.title = it }
            "TPE1", "TP1" -> applyText(payload) { fields.artist = it }
            "TALB", "TAL" -> applyText(payload) { fields.album = it }
            "TPE2", "TP2" -> applyText(payload) { fields.albumArtist = it }
            "TCON", "TCO" -> applyText(payload) { fields.genre = expandGenre(it) }
            "TYER", "TYE", "TDRC", "TDAT" -> {
                val year = decodeTextFrame(payload)?.let { parseYear(it) }
                if (year == null) false else {
                    fields.year = year
                    true
                }
            }
            "TRCK", "TRK" -> {
                val track = decodeTextFrame(payload)?.let { leadingNumber(it) }
                if (track == null) false else {
                    fields.track = track
                    true
                }
            }
            "TPOS", "TPA" -> {
                val disc = decodeTextFrame(payload)?.let { leadingNumber(it) }
                if (disc == null) false else {
                    fields.disc = disc
                    true
                }
            }
            "COMM", "COM" -> {
                if (fields.comment != null) return false
                val comment = parseDescribedText(payload)
                if (comment == null) false else {
                    fields.comment = comment
                    true
                }
            }
            "USLT", "ULT" -> {
                val lyrics = parseDescribedText(payload)
                if (lyrics == null) false else {
                    fields.lyrics = lyrics
                    true
                }
            }
            "POPM", "POP" -> {
                val rating = parsePopm(payload)
                if (rating == null) false else {
                    fields.rating = rating
                    true
                }
            }
            else -> false
        }
    }

    private inline fun applyText(payload: ByteArray, set: (String) -> Unit): Boolean {
        val text = decodeTextFrame(payload) ?: return false
        set(text)
        return true
    }

    private fun textFrame(id: String, text: String, version: Int): ByteArray {
        val payload = if (version <= 3) {
            val encoded = text.toByteArray(Charsets.UTF_16LE)
            byteArrayOf(1, 0xFF.toByte(), 0xFE.toByte()) + encoded
        } else {
            byteArrayOf(3) + text.toByteArray(Charsets.UTF_8)
        }
        return frame(id, payload, version)
    }

    private fun describedFrame(id: String, text: String, version: Int): ByteArray {
        val out = ByteArrayOutputStream()
        if (version <= 3) {
            out.write(1)
            out.write("eng".toByteArray(Charsets.ISO_8859_1))
            out.write(0)
            out.write(0)
            out.write(0xFF)
            out.write(0xFE)
            out.write(text.toByteArray(Charsets.UTF_16LE))
        } else {
            out.write(3)
            out.write("eng".toByteArray(Charsets.ISO_8859_1))
            out.write(0)
            out.write(text.toByteArray(Charsets.UTF_8))
        }
        return frame(id, out.toByteArray(), version)
    }

    private fun popmFrame(rating: Int, version: Int): ByteArray {
        val stars = rating.coerceIn(1, 5)
        val full = (stars * 255) / 5
        val out = ByteArrayOutputStream()
        out.write("SoundGiraffe".toByteArray(Charsets.ISO_8859_1))
        out.write(0)
        out.write(full)
        out.write(0)
        out.write(0)
        out.write(0)
        out.write(0)
        return frame("POPM", out.toByteArray(), version)
    }

    private fun decodeTextFrame(payload: ByteArray): String? {
        val encoding = payload[0].toInt() and 0xff
        if (encoding !in 0..3) return null
        val raw = decodeText(encoding, payload, 1, payload.size) ?: return null
        val cleaned = raw.trimEnd('\u0000').trim()
        return cleaned.ifEmpty { null }
    }

    private fun parseDescribedText(payload: ByteArray): String? {
        if (payload.size < 5) return null
        val encoding = payload[0].toInt() and 0xff
        if (encoding !in 0..3) return null
        var descriptorEnd = -1
        if (encoding == 1 || encoding == 2) {
            var i = 4
            while (i + 1 < payload.size) {
                if (payload[i].toInt() == 0 && payload[i + 1].toInt() == 0) {
                    descriptorEnd = i
                    break
                }
                i += 2
            }
        } else {
            var i = 4
            while (i < payload.size) {
                if (payload[i].toInt() == 0) {
                    descriptorEnd = i
                    break
                }
                i++
            }
        }
        if (descriptorEnd < 0) return null
        val textStart = descriptorEnd + if (encoding == 1 || encoding == 2) 2 else 1
        if (textStart >= payload.size) return null
        val raw = decodeText(encoding, payload, textStart, payload.size) ?: return null
        val cleaned = raw.trimEnd('\u0000').removePrefix("\uFEFF").trim()
        return cleaned.ifEmpty { null }
    }

    private fun decodeText(encoding: Int, data: ByteArray, from: Int, to: Int): String? {
        if (from < 0 || from > to || to > data.size) return null
        if (from == to) return ""
        return when (encoding) {
            0 -> String(data, from, to - from, Charsets.ISO_8859_1)
            1 -> decodeUtf16(data, from, to, withBom = true)
            2 -> decodeUtf16(data, from, to, withBom = false)
            3 -> String(data, from, to - from, Charsets.UTF_8)
            else -> null
        }
    }

    private fun decodeUtf16(data: ByteArray, from: Int, to: Int, withBom: Boolean): String {
        var start = from
        var littleEndian: Boolean? = null
        if (to - start >= 2) {
            val b0 = data[start].toInt() and 0xff
            val b1 = data[start + 1].toInt() and 0xff
            if (withBom) {
                if (b0 == 0xFF && b1 == 0xFE) {
                    littleEndian = true
                    start += 2
                } else if (b0 == 0xFE && b1 == 0xFF) {
                    littleEndian = false
                    start += 2
                }
            } else if (b0 == 0xFE && b1 == 0xFF) {
                start += 2
            } else if (b0 == 0xFF && b1 == 0xFE) {
                littleEndian = true
                start += 2
            }
        }
        if (withBom && littleEndian == null) {
            littleEndian = detectUtf16LittleEndian(data, start, to)
        }
        val le = littleEndian ?: false
        val length = (to - start) and 1.inv()
        if (length <= 0) return ""
        return if (le) {
            String(data, start, length, Charsets.UTF_16LE)
        } else {
            String(data, start, length, Charsets.UTF_16BE)
        }
    }

    private fun detectUtf16LittleEndian(data: ByteArray, from: Int, to: Int): Boolean {
        var evenZeros = 0
        var oddZeros = 0
        var i = from
        while (i + 1 < to) {
            if (data[i].toInt() == 0) evenZeros++
            if (data[i + 1].toInt() == 0) oddZeros++
            i += 2
        }
        return oddZeros >= evenZeros
    }

    private fun parsePopm(payload: ByteArray): Int? {
        var nul = -1
        for (i in payload.indices) {
            if (payload[i].toInt() == 0) {
                nul = i
                break
            }
        }
        if (nul < 0 || nul + 1 >= payload.size) return null
        val ratingByte = payload[nul + 1].toInt() and 0xff
        return ((ratingByte * 5 + 128) / 255).coerceIn(0, 5)
    }

    private fun parseYear(raw: String): Int? {
        val digits = raw.filter { it in '0'..'9' }.take(4)
        if (digits.length != 4) return null
        return digits.toIntOrNull()
    }

    private fun leadingNumber(raw: String): Int? {
        val head = raw.substringBefore('/').trim()
        val digits = head.takeWhile { it in '0'..'9' }
        if (digits.isEmpty()) return null
        return digits.toIntOrNull()
    }

    private fun expandGenre(raw: String): String {
        if (!raw.startsWith("(")) return raw
        val close = raw.indexOf(')')
        if (close <= 1) return raw
        val number = raw.substring(1, close).toIntOrNull() ?: return raw
        val name = GENRES.getOrNull(number) ?: return raw
        val tail = raw.substring(close + 1).trim()
        return if (tail.isEmpty()) name else "$name $tail"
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

    private fun hasId3Prefix(bytes: ByteArray): Boolean =
        bytes.size >= 3 &&
            bytes[0] == 'I'.code.toByte() &&
            bytes[1] == 'D'.code.toByte() &&
            bytes[2] == '3'.code.toByte()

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

    private fun stripLeadingId3v2(bytes: ByteArray): ByteArray {
        if (!hasId3Prefix(bytes)) return bytes
        if (bytes.size < 10) throw IOException("truncated leading ID3v2 header")
        val major = bytes[3].toInt() and 0xff
        if (major !in 2..4) throw IOException("invalid leading ID3v2 version: $major")
        val size = syncsafeInt(bytes, 6) ?: throw IOException("invalid leading ID3v2 size")
        val total = 10L + size.toLong()
        if (total > bytes.size.toLong()) throw IOException("truncated leading ID3v2 tag")
        return bytes.copyOfRange(total.toInt(), bytes.size)
    }

    private fun readFileBounded(file: File): ByteArray? = try {
        if (file.length() > MAX_ID3_EDIT_BYTES) {
            null
        } else {
            FileInputStream(file).use { readBounded(it, MAX_ID3_EDIT_BYTES) }
        }
    } catch (_: Exception) {
        null
    }

    private fun readBounded(input: InputStream, maxBytes: Int): ByteArray? = try {
        input.use { stream ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            var total = 0
            while (true) {
                val read = stream.read(buffer)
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

    private val GENRES = arrayOf(
        "Blues", "Classic Rock", "Country", "Dance", "Disco", "Funk", "Grunge", "Hip-Hop",
        "Jazz", "Metal", "New Age", "Oldies", "Other", "Pop", "R&B", "Rap", "Reggae", "Rock",
        "Techno", "Industrial", "Alternative", "Ska", "Death Metal", "Pranks", "Soundtrack",
        "Euro-Techno", "Ambient", "Trip-Hop", "Vocal", "Jazz+Funk", "Fusion", "Trance",
        "Classical", "Instrumental", "Acid", "House", "Game", "Sound Clip", "Gospel", "Noise",
        "AlternRock", "Bass", "Soul", "Punk", "Space", "Meditative", "Instrumental Pop",
        "Instrumental Rock", "Ethnic", "Gothic", "Darkwave", "Techno-Industrial", "Electronic",
        "Pop-Folk", "Eurodance", "Dream", "Southern Rock", "Comedy", "Cult", "Gangsta", "Top 40",
        "Christian Rap", "Pop/Funk", "Jungle", "Native American", "Cabaret", "New Wave",
        "Psychadelic", "Rave", "Showtunes", "Trailer", "Lo-Fi", "Tribal", "Acid Punk", "Acid Jazz",
        "Polka", "Retro", "Musical", "Rock & Roll", "Hard Rock",
    )
}
