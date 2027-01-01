package com.soundgiraffe.app

import com.soundgiraffe.app.data.QueueState
import com.soundgiraffe.app.data.QueueStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class QueueStoreTest {
    @Test
    fun encodeDecodeRoundTripsAllFields() {
        val state = QueueState(
            mediaIds = listOf("track-1", "track-2", "radio-9"),
            currentIndex = 2,
            positionMs = 12_345L,
            shuffle = true,
            repeatMode = QueueStore.REPEAT_MODE_ONE,
            volume = 0.35f,
            savedAtMs = 1_700_000_000_000L,
        )
        val decoded = QueueStore.decode(QueueStore.encode(state))
        assertEquals(state.mediaIds, decoded.mediaIds)
        assertEquals(2, decoded.currentIndex)
        assertEquals(12_345L, decoded.positionMs)
        assertTrue(decoded.shuffle)
        assertEquals(QueueStore.REPEAT_MODE_ONE, decoded.repeatMode)
        assertEquals(0.35f, decoded.volume, 0.0001f)
        assertEquals(1_700_000_000_000L, decoded.savedAtMs)
    }

    @Test
    fun decodeHandlesMissingMalformedAndOutOfRangeValues() {
        assertEquals(QueueState(), QueueStore.decode(null))
        assertEquals(QueueState(), QueueStore.decode(""))
        assertEquals(QueueState(), QueueStore.decode("{not json"))
        assertEquals(QueueState(), QueueStore.decode("""{"current_index":3}"""))

        val raw = """
            {
              "media_ids": ["a", "b"],
              "current_index": 99,
              "position_ms": -50,
              "shuffle": true,
              "repeat_mode": 42,
              "volume": 7.5,
              "saved_at_ms": 10
            }
        """.trimIndent()
        val decoded = QueueStore.decode(raw)
        assertEquals(listOf("a", "b"), decoded.mediaIds)
        assertEquals(1, decoded.currentIndex)
        assertEquals(0L, decoded.positionMs)
        assertTrue(decoded.shuffle)
        assertEquals(QueueStore.REPEAT_MODE_ONE, decoded.repeatMode)
        assertEquals(1f, decoded.volume, 0.0001f)
        assertEquals(10L, decoded.savedAtMs)
    }

    @Test
    fun moveAndReorderMoveItemsWithinBounds() {
        val items = listOf("a", "b", "c", "d")
        assertEquals(listOf("b", "c", "a", "d"), QueueStore.move(items, 0, 2))
        assertEquals(listOf("a", "d", "b", "c"), QueueStore.reorder(items, 3, 1))
        assertEquals(items, QueueStore.move(items, 1, 1))
        assertEquals(items, QueueStore.move(items, -1, 2))
        assertEquals(items, QueueStore.move(items, 1, 99))
        assertEquals(items, QueueStore.reorder(items, 99, 0))
    }

    @Test
    fun removeAtDropsOnlyValidIndex() {
        val items = listOf("a", "b", "c")
        assertEquals(listOf("a", "c"), QueueStore.removeAt(items, 1))
        assertEquals(listOf("b", "c"), QueueStore.removeAt(items, 0))
        assertEquals(listOf("a", "b"), QueueStore.removeAt(items, 2))
        assertEquals(items, QueueStore.removeAt(items, -1))
        assertEquals(items, QueueStore.removeAt(items, 3))
    }

    @Test
    fun playNextMovesItemAfterCurrent() {
        val items = listOf("a", "b", "c", "d")
        assertEquals(listOf("b", "a", "c", "d"), QueueStore.playNext(items, currentIndex = 1, index = 0))
        assertEquals(listOf("a", "b", "d", "c"), QueueStore.playNext(items, currentIndex = 1, index = 3))
        assertEquals(listOf("b", "c", "a", "d"), QueueStore.playNext(items, currentIndex = 2, index = 0))
        assertEquals(items, QueueStore.playNext(items, currentIndex = 1, index = 1))
        assertEquals(items, QueueStore.playNext(items, currentIndex = 1, index = 9))
        assertEquals(listOf("c", "a", "b", "d"), QueueStore.playNext(items, currentIndex = -1, index = 2))
        assertEquals(items, QueueStore.playNext(items, currentIndex = -1, index = 0))
        assertEquals(listOf("c", "a", "b", "d"), QueueStore.playNext(items, index = 2))
    }

    @Test
    fun moveStateTracksCurrentPlayingItem() {
        val state = QueueState(mediaIds = listOf("a", "b", "c", "d"), currentIndex = 1)
        val movedBefore = QueueStore.moveState(state, 0, 3)
        assertEquals(listOf("b", "c", "d", "a"), movedBefore.mediaIds)
        assertEquals(0, movedBefore.currentIndex)
        assertEquals("b", movedBefore.mediaIds[movedBefore.currentIndex])

        val movedAfter = QueueStore.moveState(state, 3, 0)
        assertEquals(listOf("d", "a", "b", "c"), movedAfter.mediaIds)
        assertEquals(2, movedAfter.currentIndex)
        assertEquals("b", movedAfter.mediaIds[movedAfter.currentIndex])

        val movedCurrent = QueueStore.moveState(state, 1, 3)
        assertEquals(listOf("a", "c", "d", "b"), movedCurrent.mediaIds)
        assertEquals(3, movedCurrent.currentIndex)
        assertEquals("b", movedCurrent.mediaIds[movedCurrent.currentIndex])

        assertEquals(state, QueueStore.reorderState(state, 2, 2))
    }

    @Test
    fun removeAtStateAdjustsCurrentIndexAndPosition() {
        val state = QueueState(
            mediaIds = listOf("a", "b", "c"),
            currentIndex = 1,
            positionMs = 5_000L,
        )

        val removedBefore = QueueStore.removeAtState(state, 0)
        assertEquals(listOf("b", "c"), removedBefore.mediaIds)
        assertEquals(0, removedBefore.currentIndex)
        assertEquals("b", removedBefore.mediaIds[removedBefore.currentIndex])
        assertEquals(5_000L, removedBefore.positionMs)

        val removedCurrent = QueueStore.removeAtState(state, 1)
        assertEquals(listOf("a", "c"), removedCurrent.mediaIds)
        assertEquals(1, removedCurrent.currentIndex)
        assertEquals(0L, removedCurrent.positionMs)

        val removedAfter = QueueStore.removeAtState(state, 2)
        assertEquals(listOf("a", "b"), removedAfter.mediaIds)
        assertEquals(1, removedAfter.currentIndex)
        assertEquals(5_000L, removedAfter.positionMs)

        val lastRemaining = QueueStore.removeAtState(
            QueueState(mediaIds = listOf("a"), currentIndex = 0, positionMs = 99L),
            0,
        )
        assertTrue(lastRemaining.mediaIds.isEmpty())
        assertEquals(0, lastRemaining.currentIndex)
        assertEquals(0L, lastRemaining.positionMs)
        assertEquals(state, QueueStore.removeAtState(state, 9))
    }

    @Test
    fun playNextStateKeepsCurrentItemIndexConsistent() {
        val state = QueueState(mediaIds = listOf("a", "b", "c", "d"), currentIndex = 1)
        val moveBefore = QueueStore.playNextState(state, 0)
        assertEquals(listOf("b", "a", "c", "d"), moveBefore.mediaIds)
        assertEquals(0, moveBefore.currentIndex)
        assertEquals("b", moveBefore.mediaIds[moveBefore.currentIndex])

        val moveAfter = QueueStore.playNextState(state, 3)
        assertEquals(listOf("a", "b", "d", "c"), moveAfter.mediaIds)
        assertEquals(1, moveAfter.currentIndex)
        assertEquals("b", moveAfter.mediaIds[moveAfter.currentIndex])

        assertEquals(state, QueueStore.playNextState(state, 1))
        assertEquals(state, QueueStore.playNextState(state, 8))
        assertFalse(QueueStore.playNextState(state, 0).mediaIds == state.mediaIds)
    }
}
