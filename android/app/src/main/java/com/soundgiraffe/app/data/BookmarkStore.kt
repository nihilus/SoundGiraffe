package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import java.util.UUID

data class Bookmark(
    val id: String,
    val trackId: String,
    val label: String,
    val positionMs: Long,
)

/** Persistent per-track bookmarks plus desktop-compatible time/seek parsing. */
object BookmarkStore {
    const val PREFS_NAME = "soundgiraffe"
    const val KEY_BOOKMARKS = "bookmarks"
    const val MAX_BOOKMARKS = 500

    fun load(context: Context): List<Bookmark> =
        decode(prefs(context).getString(KEY_BOOKMARKS, null))

    fun save(context: Context, bookmarks: List<Bookmark>) {
        prefs(context).edit()
            .putString(KEY_BOOKMARKS, encode(bookmarks))
            .apply()
    }

    fun encode(bookmarks: List<Bookmark>): String {
        val array = JSONArray()
        for (bookmark in bookmarks.takeLast(MAX_BOOKMARKS)) {
            array.put(
                JSONObject()
                    .put("id", bookmark.id)
                    .put("track_id", bookmark.trackId)
                    .put("label", bookmark.label)
                    .put("position_ms", bookmark.positionMs),
            )
        }
        return JSONObject().put("bookmarks", array).toString()
    }

    fun decode(raw: String?): List<Bookmark> {
        if (raw.isNullOrBlank()) return emptyList()
        val trimmed = raw.trim()
        val array = if (trimmed.startsWith("[")) {
            runCatching { JSONArray(trimmed) }.getOrNull()
        } else {
            runCatching { JSONObject(trimmed).optJSONArray("bookmarks") }.getOrNull()
        } ?: return emptyList()
        val result = ArrayList<Bookmark>(minOf(array.length(), MAX_BOOKMARKS))
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val hasId = obj.has("id")
            val hasTrack = obj.has("track_id") || obj.has("trackId")
            val hasLabel = obj.has("label")
            val hasPosition = obj.has("position_ms") || obj.has("positionMs")
            if (!hasId || !hasTrack || !hasLabel || !hasPosition) continue
            result += Bookmark(
                id = obj.optString("id", ""),
                trackId = obj.optString("track_id", obj.optString("trackId", "")),
                label = obj.optString("label", ""),
                positionMs = obj.optLong("position_ms", obj.optLong("positionMs", 0L))
                    .coerceAtLeast(0L),
            )
        }
        return result.takeLast(MAX_BOOKMARKS)
    }

    fun add(context: Context, trackId: String, label: String, positionMs: Long): Bookmark {
        val bookmarks = load(context).toMutableList()
        val added = add(bookmarks, trackId, label, positionMs)
        save(context, bookmarks)
        return added
    }

    fun add(
        bookmarks: MutableList<Bookmark>,
        trackId: String,
        label: String,
        positionMs: Long,
    ): Bookmark {
        val bookmark = Bookmark(
            id = newId(bookmarks),
            trackId = trackId,
            label = label,
            positionMs = positionMs.coerceAtLeast(0L),
        )
        bookmarks += bookmark
        trimToCap(bookmarks)
        return bookmark
    }

    fun remove(context: Context, id: String): Boolean {
        val bookmarks = load(context).toMutableList()
        val removed = remove(bookmarks, id)
        if (removed) save(context, bookmarks)
        return removed
    }

    fun remove(bookmarks: MutableList<Bookmark>, id: String): Boolean {
        val index = bookmarks.indexOfFirst { it.id == id }
        if (index < 0) return false
        bookmarks.removeAt(index)
        return true
    }

    fun forTrack(context: Context, trackId: String): List<Bookmark> =
        forTrack(load(context), trackId)

    fun forTrack(bookmarks: List<Bookmark>, trackId: String): List<Bookmark> =
        bookmarks.filter { it.trackId == trackId }

    fun nearestBefore(context: Context, trackId: String, positionMs: Long): Bookmark? =
        nearestBefore(load(context), trackId, positionMs)

    fun nearestBefore(bookmarks: List<Bookmark>, trackId: String, positionMs: Long): Bookmark? {
        var best: Bookmark? = null
        for (bookmark in bookmarks) {
            if (bookmark.trackId != trackId) continue
            if (bookmark.positionMs > positionMs) continue
            if (best == null || bookmark.positionMs >= best.positionMs) best = bookmark
        }
        return best
    }

    fun parseTime(spec: String): Long? {
        val trimmed = spec.trim()
        val (core, millis) = splitFraction(trimmed) ?: return null
        val parts = core.split(':')
        val hours: Long
        val minutes: Long
        val seconds: Long
        when (parts.size) {
            1 -> {
                hours = 0L
                minutes = 0L
                seconds = parseDigits(parts[0]) ?: return null
            }
            2 -> {
                hours = 0L
                minutes = parseDigits(parts[0]) ?: return null
                seconds = parseDigits(parts[1]) ?: return null
            }
            3 -> {
                hours = parseDigits(parts[0]) ?: return null
                minutes = parseDigits(parts[1]) ?: return null
                seconds = parseDigits(parts[2]) ?: return null
            }
            else -> return null
        }
        if (parts.size >= 2 && seconds >= 60L) return null
        if (parts.size >= 3 && minutes >= 60L) return null
        return try {
            Math.addExact(
                Math.addExact(
                    Math.addExact(
                        Math.multiplyExact(hours, 3_600_000L),
                        Math.multiplyExact(minutes, 60_000L),
                    ),
                    Math.multiplyExact(seconds, 1_000L),
                ),
                millis,
            )
        } catch (_: ArithmeticException) {
            null
        }
    }

    fun parseSeek(spec: String): Long? {
        val trimmed = spec.trim()
        if (trimmed.startsWith("+")) {
            return parseOffsetMs(trimmed.substring(1))
        }
        if (trimmed.startsWith("-")) {
            val offset = parseOffsetMs(trimmed.substring(1)) ?: return null
            return -offset
        }
        return parseOffsetMs(trimmed) ?: parseTime(trimmed)
    }

    fun formatTime(positionMs: Long): String {
        val clamped = positionMs.coerceAtLeast(0L)
        val totalSeconds = clamped / 1000L
        val millis = clamped % 1000L
        val hours = totalSeconds / 3600L
        val minutes = (totalSeconds % 3600L) / 60L
        val seconds = totalSeconds % 60L
        return if (hours > 0L) {
            String.format(Locale.ROOT, "%02d:%02d:%02d.%03d", hours, minutes, seconds, millis)
        } else {
            String.format(Locale.ROOT, "%02d:%02d.%03d", minutes, seconds, millis)
        }
    }

    private fun parseOffsetMs(spec: String): Long? {
        val trimmed = spec.trim()
        if (trimmed.isEmpty()) return null
        if (trimmed.endsWith("ms")) return parseDigits(trimmed.dropLast(2))
        if (trimmed.endsWith("s")) return parseDecimal(trimmed.dropLast(1), 1_000L)
        if (trimmed.endsWith("m")) return parseDecimal(trimmed.dropLast(1), 60_000L)
        if (trimmed.endsWith("h")) return parseDecimal(trimmed.dropLast(1), 3_600_000L)
        if (trimmed.contains(':')) return parseTime(trimmed)
        return parseDecimal(trimmed, 1_000L)
    }

    private fun parseDecimal(spec: String, unitMs: Long): Long? {
        val parts = splitFractionParts(spec.trim()) ?: return null
        val whole = parseDigits(parts.whole) ?: return null
        val scale = when (parts.digits) {
            0 -> 1L
            1 -> 10L
            2 -> 100L
            else -> 1_000L
        }
        return try {
            val wholeMs = Math.multiplyExact(whole, unitMs)
            val fracMs = Math.multiplyExact(parts.frac, unitMs) / scale
            Math.addExact(wholeMs, fracMs)
        } catch (_: ArithmeticException) {
            null
        }
    }

    private data class FractionParts(val whole: String, val frac: Long, val digits: Int)

    private fun splitFraction(spec: String): Pair<String, Long>? {
        val parts = splitFractionParts(spec) ?: return null
        val scale = when (parts.digits) {
            0 -> 1L
            1 -> 100L
            2 -> 10L
            else -> 1L
        }
        return parts.whole to parts.frac * scale
    }

    private fun splitFractionParts(spec: String): FractionParts? {
        val dot = spec.indexOf('.')
        if (dot < 0) return FractionParts(spec, 0L, 0)
        val whole = spec.substring(0, dot)
        val fracText = spec.substring(dot + 1)
        if (fracText.isEmpty() || fracText.length > 3) return null
        if (fracText.any { it !in '0'..'9' }) return null
        val frac = fracText.toLongOrNull() ?: return null
        return FractionParts(whole, frac, fracText.length)
    }

    private fun parseDigits(spec: String): Long? {
        if (spec.isEmpty() || spec.any { it !in '0'..'9' }) return null
        return spec.toLongOrNull()
    }

    private fun newId(existing: List<Bookmark>): String {
        val base = "bm-${UUID.randomUUID()}"
        var id = base
        var seq = 1
        while (existing.any { it.id == id }) {
            id = "$base-${seq.toString(16)}"
            seq += 1
        }
        return id
    }

    private fun trimToCap(bookmarks: MutableList<Bookmark>) {
        val excess = bookmarks.size - MAX_BOOKMARKS
        if (excess > 0) {
            repeat(excess) { bookmarks.removeAt(0) }
        }
    }

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
