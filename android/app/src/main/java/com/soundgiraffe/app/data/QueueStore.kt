package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject

data class QueueState(
    val mediaIds: List<String> = emptyList(),
    val currentIndex: Int = 0,
    val positionMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeatMode: Int = 0,
    val volume: Float = 1f,
    val savedAtMs: Long = 0L,
)

/**
 * Persistent playback queue helper independent of PlaybackService. It reads
 * and writes the same `playback_queue_state` SharedPreferences key, so edits
 * are stored as a pending queue that PlaybackService loads on next start.
 */
object QueueStore {
    const val PREFS_NAME = "soundgiraffe"
    const val KEY_QUEUE_STATE = "playback_queue_state"
    const val REPEAT_MODE_OFF = 0
    const val REPEAT_MODE_ALL = 1
    const val REPEAT_MODE_ONE = 2

    private const val MAX_REPEAT_MODE = REPEAT_MODE_ONE

    fun normalize(state: QueueState): QueueState {
        val ids = state.mediaIds
        val currentIndex = if (ids.isEmpty()) {
            0
        } else {
            state.currentIndex.coerceIn(0, ids.lastIndex)
        }
        val volume = if (state.volume.isFinite()) state.volume.coerceIn(0f, 1f) else 1f
        return state.copy(
            mediaIds = ids,
            currentIndex = currentIndex,
            positionMs = state.positionMs.coerceAtLeast(0L),
            repeatMode = state.repeatMode.coerceIn(0, MAX_REPEAT_MODE),
            volume = volume,
        )
    }

    fun load(context: Context): QueueState =
        decode(prefs(context).getString(KEY_QUEUE_STATE, null))

    fun save(context: Context, state: QueueState) {
        val normalized = normalize(state)
        if (normalized.mediaIds.isEmpty()) {
            clear(context)
        } else {
            val toStore = normalized.copy(savedAtMs = System.currentTimeMillis())
            prefs(context).edit()
                .putString(KEY_QUEUE_STATE, encode(toStore))
                .apply()
        }
    }

    fun clear(context: Context) {
        prefs(context).edit().remove(KEY_QUEUE_STATE).apply()
    }

    fun encode(state: QueueState): String {
        val normalized = normalize(state)
        val ids = JSONArray()
        normalized.mediaIds.forEach { ids.put(it) }
        return JSONObject()
            .put("media_ids", ids)
            .put("current_index", normalized.currentIndex)
            .put("position_ms", normalized.positionMs)
            .put("shuffle", normalized.shuffle)
            .put("repeat_mode", normalized.repeatMode)
            .put("volume", normalized.volume.toDouble())
            .put("saved_at_ms", normalized.savedAtMs)
            .toString()
    }

    fun decode(raw: String?): QueueState {
        if (raw.isNullOrBlank()) return QueueState()
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return QueueState()
        val idsArray = obj.optJSONArray("media_ids") ?: return QueueState()
        val ids = ArrayList<String>(idsArray.length())
        for (i in 0 until idsArray.length()) {
            ids += idsArray.optString(i, "")
        }
        return normalize(
            QueueState(
                mediaIds = ids,
                currentIndex = obj.optInt("current_index", 0),
                positionMs = obj.optLong("position_ms", 0L),
                shuffle = obj.optBoolean("shuffle", false),
                repeatMode = obj.optInt("repeat_mode", REPEAT_MODE_OFF),
                volume = obj.optDouble("volume", 1.0).toFloat(),
                savedAtMs = obj.optLong("saved_at_ms", 0L),
            ),
        )
    }

    /** Moves the item at [from] to [to]; out-of-range requests are a no-op. */
    fun move(items: List<String>, from: Int, to: Int): List<String> {
        if (from !in items.indices || to !in items.indices || from == to) return items.toList()
        val result = items.toMutableList()
        val moved = result.removeAt(from)
        result.add(to, moved)
        return result
    }

    fun reorder(items: List<String>, from: Int, to: Int): List<String> =
        move(items, from, to)

    fun removeAt(items: List<String>, index: Int): List<String> {
        if (index !in items.indices) return items.toList()
        val result = items.toMutableList()
        result.removeAt(index)
        return result
    }

    /**
     * Moves the item at [index] to directly after the current track, or to
     * the front when [currentIndex] is out of range.
     */
    fun playNext(items: List<String>, currentIndex: Int, index: Int): List<String> {
        if (index !in items.indices) return items.toList()
        if (currentIndex !in items.indices) {
            return if (index == 0) items.toList() else move(items, index, 0)
        }
        if (index == currentIndex) return items.toList()
        val result = items.toMutableList()
        val moved = result.removeAt(index)
        val newCurrentIndex = if (index < currentIndex) currentIndex - 1 else currentIndex
        val insertAt = (newCurrentIndex + 1).coerceIn(0, result.size)
        result.add(insertAt, moved)
        return result
    }

    fun playNext(items: List<String>, index: Int): List<String> =
        playNext(items, currentIndex = -1, index = index)

    fun moveState(state: QueueState, from: Int, to: Int): QueueState {
        val normalized = normalize(state)
        if (from !in normalized.mediaIds.indices || to !in normalized.mediaIds.indices || from == to) {
            return normalized
        }
        val current = normalized.currentIndex
        val newCurrent = when {
            current == from -> to
            from < current && to >= current -> current - 1
            from > current && to <= current -> current + 1
            else -> current
        }
        return normalize(
            normalized.copy(
                mediaIds = move(normalized.mediaIds, from, to),
                currentIndex = newCurrent,
            ),
        )
    }

    fun reorderState(state: QueueState, from: Int, to: Int): QueueState =
        moveState(state, from, to)

    fun removeAtState(state: QueueState, index: Int): QueueState {
        val normalized = normalize(state)
        if (index !in normalized.mediaIds.indices) return normalized
        val newIds = removeAt(normalized.mediaIds, index)
        if (newIds.isEmpty()) {
            return normalized.copy(mediaIds = emptyList(), currentIndex = 0, positionMs = 0L)
        }
        val newCurrent = when {
            index == normalized.currentIndex -> index.coerceAtMost(newIds.lastIndex)
            index < normalized.currentIndex -> normalized.currentIndex - 1
            else -> normalized.currentIndex
        }
        return normalize(
            normalized.copy(
                mediaIds = newIds,
                currentIndex = newCurrent,
                positionMs = if (index == normalized.currentIndex) 0L else normalized.positionMs,
            ),
        )
    }

    fun playNextState(state: QueueState, index: Int): QueueState {
        val normalized = normalize(state)
        if (index !in normalized.mediaIds.indices) return normalized
        if (normalized.mediaIds.isEmpty()) return normalized
        if (index == normalized.currentIndex) return normalized
        val newIds = playNext(normalized.mediaIds, normalized.currentIndex, index)
        val newCurrent = if (index < normalized.currentIndex) {
            normalized.currentIndex - 1
        } else {
            normalized.currentIndex
        }
        return normalize(normalized.copy(mediaIds = newIds, currentIndex = newCurrent))
    }

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
