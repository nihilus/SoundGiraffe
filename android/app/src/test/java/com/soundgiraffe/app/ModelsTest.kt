package com.soundgiraffe.app

import com.soundgiraffe.app.data.formatDuration
import org.junit.Assert.assertEquals
import org.junit.Test

class ModelsTest {
    @Test
    fun formatDurationZeroAndSubSecond() {
        assertEquals("0:00", formatDuration(0L))
        assertEquals("0:00", formatDuration(999L))
    }

    @Test
    fun formatDurationMinutesAndSeconds() {
        assertEquals("0:01", formatDuration(1_000L))
        assertEquals("0:09", formatDuration(9_999L))
        assertEquals("1:01", formatDuration(61_000L))
        assertEquals("59:59", formatDuration(3_599_999L))
    }

    @Test
    fun formatDurationWithHours() {
        assertEquals("1:00:00", formatDuration(3_600_000L))
        assertEquals("1:01:01", formatDuration(3_661_000L))
        assertEquals("12:34:56", formatDuration(45_296_000L))
    }
}
