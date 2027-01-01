package com.soundgiraffe.app.data

/** XSPF and PLS playlist import/export compatible with the desktop formats. */
object PlaylistCodecs {
    private const val XSPF_NAMESPACE = "http://xspf.org/ns/0/"

    fun exportXspf(name: String, tracks: List<Track>): String = buildString {
        append("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")
        append("<playlist version=\"1\" xmlns=\"$XSPF_NAMESPACE\">\n")
        append("  <title>").append(escapeXml(name)).append("</title>\n")
        append("  <trackList>\n")
        for (track in tracks) {
            append("    <track>\n")
            append("      <location>").append(escapeXml(locationOf(track))).append("</location>\n")
            if (track.title.isNotEmpty()) {
                append("      <title>").append(escapeXml(track.title)).append("</title>\n")
            }
            if (track.artist.isNotEmpty()) {
                append("      <creator>").append(escapeXml(track.artist)).append("</creator>\n")
            }
            if (track.album.isNotEmpty()) {
                append("      <album>").append(escapeXml(track.album)).append("</album>\n")
            }
            if (track.durationMs > 0) {
                append("      <duration>").append(track.durationMs).append("</duration>\n")
            }
            append("    </track>\n")
        }
        append("  </trackList>\n")
        append("</playlist>\n")
    }

    fun exportPls(tracks: List<Track>): String = buildString {
        append("[playlist]\n")
        append("NumberOfEntries=").append(tracks.size).append('\n')
        append("Version=2\n\n")
        tracks.forEachIndexed { index, track ->
            val n = index + 1
            val seconds = if (track.durationMs > 0) (track.durationMs + 500) / 1000 else -1
            append("File$n=").append(plsField(locationOf(track))).append('\n')
            append("Title$n=").append(plsField(track.title)).append('\n')
            append("Length$n=").append(seconds).append('\n')
            if (index < tracks.lastIndex) append('\n')
        }
    }

    fun parsePls(text: String): List<String> {
        val byIndex = sortedMapOf<Int, String>()
        for (raw in text.lineSequence()) {
            val line = raw.trim()
            if (line.isEmpty() || line.startsWith(';') || line.startsWith('#') || line.startsWith('[')) {
                continue
            }
            val eq = line.indexOf('=')
            if (eq < 0) continue
            val key = line.substring(0, eq).trim()
            if (!key.startsWith("file", ignoreCase = true)) continue
            val index = key.substring(4).toIntOrNull() ?: continue
            val value = line.substring(eq + 1).trim()
            if (value.isNotEmpty()) byIndex[index] = value
        }
        return byIndex.values.toList()
    }

    fun parseXspf(text: String): List<String> {
        val locations = mutableListOf<String>()
        val current = StringBuilder()
        var inLocation = false
        var pos = 0
        while (pos < text.length) {
            val lt = text.indexOf('<', pos)
            if (inLocation && lt >= 0) {
                current.append(unescapeEntities(text.substring(pos, lt)))
            }
            if (lt < 0) break
            val gt = text.indexOf('>', lt + 1)
            if (gt < 0) break
            val tag = text.substring(lt + 1, gt).trim()
            if (tag.startsWith("!--")) {
                val end = text.indexOf("-->", lt + 4)
                pos = if (end < 0) gt + 1 else end + 3
                continue
            }
            if (tag.startsWith("![CDATA[")) {
                val end = text.indexOf("]]>", lt + 9)
                if (inLocation && end >= 0) current.append(text, lt + 9, end)
                pos = if (end < 0) gt + 1 else end + 3
                continue
            }
            val isClosing = tag.startsWith("/")
            val name = (if (isClosing) tag.substring(1) else tag)
                .takeWhile { !it.isWhitespace() && it != '/' }
                .substringAfter(':')
            if (name.equals("location", ignoreCase = true)) {
                if (isClosing) {
                    val value = current.toString().trim()
                    if (value.isNotEmpty()) locations += value
                    current.setLength(0)
                    inLocation = false
                } else if (!tag.endsWith("/")) {
                    current.setLength(0)
                    inLocation = true
                }
            }
            pos = gt + 1
        }
        return locations
    }

    private fun locationOf(track: Track): String = track.uri.ifBlank { track.path }

    private fun plsField(value: String): String = value.replace('\r', ' ').replace('\n', ' ')

    private fun escapeXml(value: String): String = buildString(value.length) {
        for (c in value) {
            when (c) {
                '&' -> append("&amp;")
                '<' -> append("&lt;")
                '>' -> append("&gt;")
                '"' -> append("&quot;")
                '\'' -> append("&apos;")
                else -> append(c)
            }
        }
    }

    private fun unescapeEntities(value: String): String {
        if ('&' !in value) return value
        return buildString(value.length) {
            var i = 0
            while (i < value.length) {
                if (value[i] != '&') {
                    append(value[i])
                    i++
                    continue
                }
                val semi = value.indexOf(';', i + 1)
                if (semi < 0 || semi - i > 12) {
                    append('&')
                    i++
                    continue
                }
                val entity = value.substring(i + 1, semi)
                val decoded: String? = when {
                    entity == "amp" -> "&"
                    entity == "lt" -> "<"
                    entity == "gt" -> ">"
                    entity == "quot" -> "\""
                    entity == "apos" -> "'"
                    entity == "nbsp" -> "\u00A0"
                    entity.startsWith("#x", ignoreCase = true) ->
                        entity.substring(2).toIntOrNull(16)?.toUnicodeString()
                    entity.startsWith("#") ->
                        entity.substring(1).toIntOrNull(10)?.toUnicodeString()
                    else -> null
                }
                if (decoded != null) {
                    append(decoded)
                    i = semi + 1
                } else {
                    append('&')
                    i++
                }
            }
        }
    }

    private fun Int.toUnicodeString(): String? =
        if (Character.isValidCodePoint(this)) String(Character.toChars(this)) else null
}
