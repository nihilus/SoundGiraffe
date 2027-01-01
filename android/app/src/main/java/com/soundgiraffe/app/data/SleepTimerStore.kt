package com.soundgiraffe.app.data

import android.content.Context
import android.content.SharedPreferences

/** Persistent sleep-timer deadline with pure countdown arithmetic helpers. */
object SleepTimerStore {
    const val PREFS_NAME = "soundgiraffe"
    const val KEY_DEADLINE_MS = "sleep_timer_deadline_ms"
    const val MINUTE_MS = 60_000L

    fun deadlineMs(context: Context): Long =
        prefs(context).getLong(KEY_DEADLINE_MS, 0L).coerceAtLeast(0L)

    fun setTimer(context: Context, minutes: Int): Long {
        val deadline = deadlineFor(System.currentTimeMillis(), minutes)
        prefs(context).edit().putLong(KEY_DEADLINE_MS, deadline).apply()
        return deadline
    }

    fun cancel(context: Context) {
        prefs(context).edit().remove(KEY_DEADLINE_MS).apply()
    }

    fun remainingMs(context: Context, now: Long = System.currentTimeMillis()): Long =
        remainingFor(deadlineMs(context), now)

    fun isExpired(context: Context): Boolean =
        expired(deadlineMs(context), System.currentTimeMillis())

    fun deadlineFor(nowMs: Long, minutes: Int): Long =
        nowMs + minutes.coerceAtLeast(0).toLong() * MINUTE_MS

    fun setTimer(nowMs: Long, minutes: Int): Long = deadlineFor(nowMs, minutes)

    fun remainingFor(deadlineMs: Long, nowMs: Long): Long =
        if (deadlineMs <= 0L) 0L else (deadlineMs - nowMs).coerceAtLeast(0L)

    fun remainingMs(deadlineMs: Long, nowMs: Long): Long = remainingFor(deadlineMs, nowMs)

    fun expired(deadlineMs: Long, nowMs: Long): Boolean =
        deadlineMs > 0L && nowMs >= deadlineMs

    fun isExpired(deadlineMs: Long, nowMs: Long): Boolean = expired(deadlineMs, nowMs)

    fun formatRemaining(ms: Long): String {
        val totalSeconds = ms.coerceAtLeast(0L) / 1000L
        val seconds = totalSeconds % 60L
        val minutes = (totalSeconds / 60L) % 60L
        val hours = totalSeconds / 3600L
        val secondsText = seconds.toString().padStart(2, '0')
        val minutesText = minutes.toString().padStart(2, '0')
        return if (hours > 0L) {
            "$hours:$minutesText:$secondsText"
        } else {
            "$minutesText:$secondsText"
        }
    }

    private fun prefs(context: Context): SharedPreferences =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
}
