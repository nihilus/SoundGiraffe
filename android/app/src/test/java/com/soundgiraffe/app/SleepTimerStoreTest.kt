package com.soundgiraffe.app

import com.soundgiraffe.app.data.SleepTimerStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SleepTimerStoreTest {
    @Test
    fun setTimerComputesDeadlineFromMinutes() {
        assertEquals(1_300_000L, SleepTimerStore.setTimer(1_000_000L, 5))
        assertEquals(3_700_000L, SleepTimerStore.setTimer(1_000_000L, 60))
        assertEquals(1_000_000L, SleepTimerStore.setTimer(1_000_000L, 0))
        assertEquals(1_000_000L, SleepTimerStore.setTimer(1_000_000L, -10))
        assertEquals(1_300_000L, SleepTimerStore.deadlineFor(1_000_000L, 5))
    }

    @Test
    fun remainingCountsDownAndClampsAtZero() {
        val deadline = SleepTimerStore.setTimer(1_000L, 5)
        assertEquals(300_000L, SleepTimerStore.remainingMs(deadline, 1_000L))
        assertEquals(299_000L, SleepTimerStore.remainingMs(deadline, 2_000L))
        assertEquals(1_000L, SleepTimerStore.remainingMs(deadline, 300_000L))
        assertEquals(0L, SleepTimerStore.remainingMs(deadline, 301_000L))
        assertEquals(0L, SleepTimerStore.remainingMs(deadline, 999_000L))
        assertEquals(0L, SleepTimerStore.remainingMs(0L, 999_000L))
        assertEquals(0L, SleepTimerStore.remainingFor(0L, 1_000L))
        assertEquals(1_000L, SleepTimerStore.remainingFor(deadline, 300_000L))
    }

    @Test
    fun expirationRequiresAnActiveDeadline() {
        val deadline = SleepTimerStore.setTimer(1_000L, 5)
        assertFalse(SleepTimerStore.isExpired(0L, 999_999L))
        assertFalse(SleepTimerStore.isExpired(deadline, 1_000L))
        assertFalse(SleepTimerStore.isExpired(deadline, 300_999L))
        assertTrue(SleepTimerStore.isExpired(deadline, 301_000L))
        assertTrue(SleepTimerStore.isExpired(deadline, 400_000L))
        assertFalse(SleepTimerStore.expired(0L, 0L))
    }

    @Test
    fun formatRemainingUsesMinutesOrHours() {
        assertEquals("00:00", SleepTimerStore.formatRemaining(0L))
        assertEquals("00:00", SleepTimerStore.formatRemaining(999L))
        assertEquals("00:00", SleepTimerStore.formatRemaining(-5_000L))
        assertEquals("00:01", SleepTimerStore.formatRemaining(1_000L))
        assertEquals("00:05", SleepTimerStore.formatRemaining(5_000L))
        assertEquals("00:59", SleepTimerStore.formatRemaining(59_000L))
        assertEquals("01:00", SleepTimerStore.formatRemaining(60_000L))
        assertEquals("01:30", SleepTimerStore.formatRemaining(90_000L))
        assertEquals("59:59", SleepTimerStore.formatRemaining(3_599_000L))
        assertEquals("1:00:00", SleepTimerStore.formatRemaining(3_600_000L))
        assertEquals("1:01:01", SleepTimerStore.formatRemaining(3_661_000L))
        assertEquals("1:02:03", SleepTimerStore.formatRemaining(3_723_000L))
        assertEquals("10:00:00", SleepTimerStore.formatRemaining(36_000_000L))
    }
}
