package com.soundgiraffe.app.data

import java.util.Locale

data class QueryTerm(val field: String?, val op: String, val value: String)

/** Advanced search syntax: field:value, quoted values, numeric comparisons and AND terms. */
object QueryParser {
    private val COMPARISON_OPS = listOf(">=", "<=", ">", "<", "=")

    fun parse(input: String): List<QueryTerm> {
        val terms = mutableListOf<QueryTerm>()
        val scanner = TokenScanner(input)
        while (true) {
            val token = scanner.next() ?: break
            if (!token.startedQuoted && token.text.equals("AND", ignoreCase = true)) continue
            parseToken(token)?.let { terms += it }
        }
        return terms
    }

    fun matches(track: Track, terms: List<QueryTerm>): Boolean = terms.all { matchesTerm(track, it) }

    private fun parseToken(token: RawToken): QueryTerm? {
        val text = token.text
        if (text.isEmpty()) return null
        if (token.startedQuoted) return QueryTerm(null, ":", text)

        val comparisonAt = findOperator(text, token.literalRanges, COMPARISON_OPS)
        if (comparisonAt >= 0) {
            val op = COMPARISON_OPS.first { text.startsWith(it, comparisonAt) }
            val field = text.substring(0, comparisonAt).trimEnd(':', ' ').lowercase(Locale.ROOT)
            if (field.isEmpty()) return QueryTerm(null, ":", text)
            val value = text.substring(comparisonAt + op.length).removePrefix(":").trim()
            return QueryTerm(field, op, value)
        }
        val colonAt = findOperator(text, token.literalRanges, listOf(":"))
        if (colonAt >= 0) {
            val field = text.substring(0, colonAt).lowercase(Locale.ROOT)
            if (field.isEmpty()) return QueryTerm(null, ":", text)
            var value = text.substring(colonAt + 1).trim()
            var op = ":"
            if (value.startsWith("=")) {
                op = "="
                value = value.substring(1).trim()
            }
            return QueryTerm(field, op, value)
        }
        return QueryTerm(null, ":", text)
    }

    private fun findOperator(text: String, ranges: List<IntRange>, ops: List<String>): Int {
        for (range in ranges) {
            var i = range.first
            while (i <= range.last) {
                for (op in ops) {
                    if (i + op.length - 1 <= range.last && text.startsWith(op, i)) return i
                }
                i++
            }
        }
        return -1
    }

    private fun matchesTerm(track: Track, term: QueryTerm): Boolean {
        val field = term.field?.lowercase(Locale.ROOT)
        if (field == null) {
            if (term.op !in setOf(":", "=")) return false
            val needle = term.value
            return needle.isEmpty() || searchable(track).any { it.contains(needle, ignoreCase = true) }
        }
        val numeric = numericValue(track, field)
        if (numeric != null) {
            val rhs = term.value.toDoubleOrNull() ?: return false
            return when (term.op) {
                ">=" -> numeric >= rhs
                "<=" -> numeric <= rhs
                ">" -> numeric > rhs
                "<" -> numeric < rhs
                "=", ":" -> numeric == rhs
                else -> false
            }
        }
        val actual = stringValue(track, field) ?: return false
        return when (term.op) {
            "=" -> actual.equals(term.value, ignoreCase = true)
            ":" -> actual.contains(term.value, ignoreCase = true)
            else -> false
        }
    }

    private fun searchable(track: Track): List<String> =
        listOf(track.title, track.artist, track.album, track.genre)

    private fun numericValue(track: Track, field: String): Double? = when (field) {
        "rating" -> track.rating.toDouble()
        "year" -> track.year.toDouble()
        "playcount", "play_count", "plays" -> track.playCount.toDouble()
        "duration", "durationms", "duration_ms" -> track.durationMs.toDouble()
        else -> null
    }

    private fun stringValue(track: Track, field: String): String? = when (field) {
        "title" -> track.title
        "artist" -> track.artist
        "album" -> track.album
        "genre" -> track.genre
        "path" -> track.path
        "uri" -> track.uri
        "id" -> track.id
        else -> null
    }

    private data class RawToken(
        val text: String,
        val startedQuoted: Boolean,
        val literalRanges: List<IntRange>,
    )

    private class TokenScanner(private val input: String) {
        private var pos = 0

        fun next(): RawToken? {
            while (pos < input.length && input[pos].isWhitespace()) pos++
            if (pos >= input.length) return null
            val text = StringBuilder()
            val ranges = mutableListOf<IntRange>()
            var startedQuoted = false
            var first = true
            while (pos < input.length && !input[pos].isWhitespace()) {
                val c = input[pos]
                if (c == '"' || c == '\'') {
                    if (first) startedQuoted = true
                    pos++
                    while (pos < input.length && input[pos] != c) {
                        if (input[pos] == '\\' && pos + 1 < input.length) {
                            pos++
                            when (input[pos]) {
                                'n' -> text.append('\n')
                                't' -> text.append('\t')
                                else -> text.append(input[pos])
                            }
                        } else {
                            text.append(input[pos])
                        }
                        pos++
                    }
                    if (pos < input.length) pos++
                } else {
                    val start = text.length
                    text.append(c)
                    ranges += start..start
                    pos++
                }
                first = false
            }
            return RawToken(text.toString(), startedQuoted, mergeRanges(ranges))
        }

        private fun mergeRanges(ranges: List<IntRange>): List<IntRange> {
            if (ranges.isEmpty()) return emptyList()
            val merged = mutableListOf<IntRange>()
            var start = ranges.first().first
            var end = ranges.first().last
            for (r in ranges.drop(1)) {
                if (r.first == end + 1) {
                    end = r.last
                } else {
                    merged += start..end
                    start = r.first
                    end = r.last
                }
            }
            merged += start..end
            return merged
        }
    }
}
