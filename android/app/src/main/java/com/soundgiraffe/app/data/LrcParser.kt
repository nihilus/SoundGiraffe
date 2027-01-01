package com.soundgiraffe.app.data

data class LyricLine(val timeMs: Long, val text: String)

/**
 * LRC parser mirroring the desktop `parse_lrc`, `active_lyric_line` and
 * `plain_lyrics` behaviour in `src/web.rs`.
 */
object LrcParser {
    fun parse(lrc: String): List<LyricLine> {
        val out = ArrayList<LyricLine>()
        for (rawLine in stripBom(lrc).lines()) {
            var rest = rawLine.trim()
            val stamps = ArrayList<Long>()
            while (rest.startsWith("[")) {
                val end = rest.indexOf(']', startIndex = 1)
                if (end < 0) break
                val tag = rest.substring(1, end)
                rest = rest.substring(end + 1).trimStart()
                val ms = parseTimestamp(tag)
                if (ms != null) stamps.add(ms)
            }
            val text = rest.trim()
            if (text.isEmpty()) continue
            for (ms in stamps) out.add(LyricLine(ms, text))
        }
        return out.sortedBy { it.timeMs }
    }

    /**
     * Index of the last lyric line whose timestamp is at or before
     * `positionMs`. Equal timestamps pick the later line; returns null when
     * the list is empty or the position is before the first line.
     */
    fun activeLineIndex(lines: List<LyricLine>, positionMs: Long): Int? {
        var best: Int? = null
        var bestTime = Long.MIN_VALUE
        for ((idx, line) in lines.withIndex()) {
            if (line.timeMs > positionMs) continue
            if (best == null || line.timeMs > bestTime ||
                (line.timeMs == bestTime && idx > best)
            ) {
                best = idx
                bestTime = line.timeMs
            }
        }
        return best
    }

    fun activeLine(lines: List<LyricLine>, positionMs: Long): Int? =
        activeLineIndex(lines, positionMs)

    fun plainText(lrc: String): String {
        val out = ArrayList<String>()
        for (rawLine in stripBom(lrc).lines()) {
            var s = rawLine.trim()
            while (s.startsWith("[")) {
                val end = s.indexOf(']')
                if (end < 0) break
                s = s.substring(end + 1).trimStart()
            }
            if (s.isNotEmpty()) out.add(s)
        }
        return out.joinToString("\n")
    }

    private fun stripBom(s: String): String = s.trimStart('\uFEFF')

    private fun parseNumber(s: String): Long? {
        if (s.isEmpty() || s.any { it !in '0'..'9' }) return null
        return s.toLongOrNull()
    }

    private fun parseTimestamp(tag: String): Long? {
        val firstColon = tag.indexOf(':')
        if (firstColon < 0) return null
        val first = tag.substring(0, firstColon)
        val rest = tag.substring(firstColon + 1)
        val secondColon = rest.indexOf(':')
        val hours: Long
        val minutesRaw: String
        val timeRaw: String
        if (secondColon >= 0) {
            hours = parseNumber(first) ?: return null
            minutesRaw = rest.substring(0, secondColon)
            timeRaw = rest.substring(secondColon + 1)
        } else {
            hours = 0L
            minutesRaw = first
            timeRaw = rest
        }
        val minutes = parseNumber(minutesRaw) ?: return null
        val dot = timeRaw.indexOf('.')
        val secondsRaw: String
        val frac: String?
        if (dot >= 0) {
            secondsRaw = timeRaw.substring(0, dot)
            frac = timeRaw.substring(dot + 1)
        } else {
            secondsRaw = timeRaw
            frac = null
        }
        val seconds = parseNumber(secondsRaw) ?: return null
        val millis: Long
        if (frac != null) {
            if (frac.isEmpty() || frac.length > 3) return null
            val fracValue = parseNumber(frac) ?: return null
            millis = fracValue * POW10[3 - frac.length]
        } else {
            millis = 0L
        }
        val total = hours * 3_600_000L + minutes * 60_000L +
            seconds * 1_000L + millis
        return if (total < 0L) Long.MAX_VALUE else total
    }

    private val POW10 = longArrayOf(1L, 10L, 100L, 1000L)
}
