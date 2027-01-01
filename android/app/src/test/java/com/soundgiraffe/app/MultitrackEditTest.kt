package com.soundgiraffe.app

import com.soundgiraffe.app.data.DecodedAudio
import com.soundgiraffe.app.data.MultitrackSession
import com.soundgiraffe.app.data.TimelineHistory
import com.soundgiraffe.app.data.TrackClip
import com.soundgiraffe.app.data.TrackLane
import com.soundgiraffe.app.data.moveClip
import com.soundgiraffe.app.data.setClipFade
import com.soundgiraffe.app.data.setClipGain
import com.soundgiraffe.app.data.splitClip
import com.soundgiraffe.app.data.trimClip
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class MultitrackEditTest {
    private fun assertClose(expected: Float, actual: Float, tolerance: Float = 1e-4f) {
        assertTrue(
            "expected $expected but was $actual (tolerance $tolerance)",
            abs(expected - actual) <= tolerance,
        )
    }

    private fun editSession(
        clip: TrackClip = TrackClip(
            path = "/audio/tone.wav",
            offsetMs = 100,
            startMs = 100,
            endMs = 900,
            gainDb = 0f,
        ),
    ): MultitrackSession = MultitrackSession.new("Edit Session").copy(
        sampleRate = 8_000,
        tracks = listOf(
            TrackLane(
                id = "t1",
                name = "Tone",
                clips = listOf(clip),
            ),
        ),
    )

    @Test
    fun moveClipUpdatesOffsetWithoutMutatingInput() {
        val original = editSession()
        val moved = moveClip(original, 0, 0, 350)

        assertEquals(350L, moved.tracks[0].clips[0].offsetMs)
        assertEquals(100L, original.tracks[0].clips[0].offsetMs)
        assertEquals(350L, original.moveClip(0, 0, 350).tracks[0].clips[0].offsetMs)

        val laneError = assertThrows(IllegalArgumentException::class.java) {
            moveClip(original, 1, 0, 0)
        }
        assertTrue(laneError.message.orEmpty().contains("track index 1"))
        val clipError = assertThrows(IllegalArgumentException::class.java) {
            moveClip(original, 0, 3, 0)
        }
        assertTrue(clipError.message.orEmpty().contains("clip index 3"))
        assertThrows(IllegalArgumentException::class.java) {
            moveClip(original, 0, 0, -1)
        }
    }

    @Test
    fun trimClipUpdatesRangeAndValidates() {
        val original = editSession()
        val trimmed = trimClip(original, 0, 0, 200, 700)

        assertEquals(200L, trimmed.tracks[0].clips[0].startMs)
        assertEquals(700L, trimmed.tracks[0].clips[0].endMs)
        assertEquals(100L, original.tracks[0].clips[0].startMs)
        assertEquals(900L, original.tracks[0].clips[0].endMs)

        val openEnded = trimClip(trimmed, 0, 0, 200, null)
        assertNull(openEnded.tracks[0].clips[0].endMs)

        val orderError = assertThrows(IllegalArgumentException::class.java) {
            trimClip(original, 0, 0, 300, 300)
        }
        assertTrue(orderError.message.orEmpty().contains("end_ms"))
        assertThrows(IllegalArgumentException::class.java) {
            trimClip(original, 0, 0, -1, 100)
        }
        assertThrows(IllegalArgumentException::class.java) {
            trimClip(original, 2, 0, 0, 100)
        }
    }

    @Test
    fun splitClipSplitsTrimAndFades() {
        val original = editSession(
            TrackClip(
                path = "/audio/tone.wav",
                offsetMs = 200,
                startMs = 100,
                endMs = 900,
                gainDb = -3f,
                fadeInMs = 40,
                fadeOutMs = 60,
            ),
        )
        val split = splitClip(original, 0, 0, 600)

        assertEquals(2, split.tracks[0].clips.size)
        assertEquals(1, original.tracks[0].clips.size)
        assertEquals(1_000L, split.durationMs())

        val left = split.tracks[0].clips[0]
        assertEquals(200L, left.offsetMs)
        assertEquals(100L, left.startMs)
        assertEquals(500L, left.endMs)
        assertEquals(-3f, left.gainDb, 0.001f)
        assertEquals(40L, left.fadeInMs)
        assertEquals(0L, left.fadeOutMs)

        val right = split.tracks[0].clips[1]
        assertEquals(600L, right.offsetMs)
        assertEquals(500L, right.startMs)
        assertEquals(900L, right.endMs)
        assertEquals(-3f, right.gainDb, 0.001f)
        assertEquals(0L, right.fadeInMs)
        assertEquals(60L, right.fadeOutMs)
    }

    @Test
    fun splitClipUsesSuppliedDurationForOpenEndedClip() {
        val original = editSession(
            TrackClip(
                path = "/audio/tone.wav",
                offsetMs = 200,
                startMs = 100,
                gainDb = -2f,
                fadeInMs = 30,
                fadeOutMs = 70,
            ),
        )
        val split = splitClip(
            original,
            0,
            0,
            600,
            mapOf("/audio/tone.wav" to 900L),
        )
        assertEquals(2, split.tracks[0].clips.size)
        val left = split.tracks[0].clips[0]
        val right = split.tracks[0].clips[1]
        assertEquals(500L, left.endMs)
        assertEquals(600L, right.offsetMs)
        assertEquals(500L, right.startMs)
        assertNull(right.endMs)
        assertEquals(30L, left.fadeInMs)
        assertEquals(70L, right.fadeOutMs)

        val missingDuration = assertThrows(IllegalArgumentException::class.java) {
            splitClip(original, 0, 0, 600)
        }
        assertTrue(missingDuration.message.orEmpty().contains("duration"))
    }

    @Test
    fun splitClipRejectsPointsOutsideTheClip() {
        val original = editSession()
        val before = assertThrows(IllegalArgumentException::class.java) {
            splitClip(original, 0, 0, 100)
        }
        assertTrue(before.message.orEmpty().contains("at or before"))
        val after = assertThrows(IllegalArgumentException::class.java) {
            splitClip(original, 0, 0, 1_000)
        }
        assertTrue(after.message.orEmpty().contains("at or after"))
        assertThrows(IllegalArgumentException::class.java) {
            splitClip(original, 0, 2, 500)
        }
    }

    @Test
    fun setClipGainAndFadesPersistThroughJson() {
        val original = editSession()
        val gained = setClipGain(original, 0, 0, -4.5f)
        assertEquals(-4.5f, gained.tracks[0].clips[0].gainDb, 0.001f)
        assertEquals(0f, original.tracks[0].clips[0].gainDb, 0.001f)
        assertThrows(IllegalArgumentException::class.java) {
            setClipGain(original, 0, 0, Float.POSITIVE_INFINITY)
        }

        val faded = setClipFade(gained, 0, 0, 120, 340)
        assertEquals(120L, faded.tracks[0].clips[0].fadeInMs)
        assertEquals(340L, faded.tracks[0].clips[0].fadeOutMs)
        assertEquals(0L, gained.tracks[0].clips[0].fadeInMs)
        assertThrows(IllegalArgumentException::class.java) {
            setClipFade(original, 0, 0, -1, 0)
        }
        assertThrows(IllegalArgumentException::class.java) {
            setClipFade(original, 0, 0, 0, -1)
        }

        val json = faded.toJson()
        assertTrue(json.contains("\"fade_in_ms\""))
        assertTrue(json.contains("\"fade_out_ms\""))
        assertEquals(faded, MultitrackSession.fromJson(json))

        val legacy = """
            {
              "format": "soundgiraffe-multitrack",
              "version": 1,
              "name": "Legacy",
              "sample_rate": 8000,
              "tracks": [
                {
                  "id": "t1", "name": "Tone",
                  "clips": [
                    {"path": "/audio/tone.wav", "offset_ms": 10, "start_ms": 0, "end_ms": 500}
                  ]
                }
              ]
            }
        """.trimIndent()
        val loaded = MultitrackSession.fromJson(legacy)
        assertEquals(0L, loaded.tracks[0].clips[0].fadeInMs)
        assertEquals(0L, loaded.tracks[0].clips[0].fadeOutMs)
        assertEquals(loaded, MultitrackSession.fromJson(loaded.toJson()))
    }

    @Test
    fun mixdownAppliesFadeEnvelopes() {
        val source = DecodedAudio(FloatArray(800) { 0.5f }, 1, 8_000)
        val session = MultitrackSession.new("Fade Mix").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Tone",
                    clips = listOf(
                        TrackClip(
                            path = "/audio/tone.wav",
                            offsetMs = 0,
                            startMs = 0,
                            endMs = 100,
                            gainDb = 0f,
                            fadeInMs = 25,
                            fadeOutMs = 25,
                        ),
                    ),
                ),
            ),
        )
        val mix = session.mixdown(mapOf("/audio/tone.wav" to source))
        assertEquals(800 * 2, mix.size)

        assertClose(0f, mix[0 * 2])
        assertClose(0.25f, mix[100 * 2])
        assertClose(0.5f, mix[300 * 2])
        assertClose(0.5f, mix[400 * 2])
        assertClose(0.5f * 0.995f, mix[600 * 2])
        assertClose(0.5f * 0.495f, mix[700 * 2])
        assertClose(0f, mix[799 * 2])
        assertClose(mix[400 * 2], mix[400 * 2 + 1])
    }

    @Test
    fun mixdownMultipliesOverlappingFadeInAndFadeOut() {
        val source = DecodedAudio(FloatArray(800) { 0.5f }, 1, 8_000)
        val session = MultitrackSession.new("Full Fade").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Tone",
                    clips = listOf(
                        TrackClip(
                            path = "/audio/tone.wav",
                            offsetMs = 0,
                            startMs = 0,
                            endMs = 100,
                            fadeInMs = 100,
                            fadeOutMs = 100,
                        ),
                    ),
                ),
            ),
        )
        val mix = session.mixdown(mapOf("/audio/tone.wav" to source))
        assertClose(0f, mix[0])
        assertClose(0f, mix[799 * 2])
        val expected = 0.5f * (400f / 800f) * (399f / 800f)
        assertClose(expected, mix[400 * 2])
    }

    @Test
    fun timelineHistorySupportsUndoRedoAndClearsRedoOnNewEdit() {
        val initial = editSession()
        val history = TimelineHistory(initial)
        assertFalse(history.canUndo)
        assertFalse(history.canRedo)
        assertNull(history.undo())
        assertNull(history.redo())

        val moved = history.record(moveClip(history.current, 0, 0, 300))
        assertEquals(300L, moved.tracks[0].clips[0].offsetMs)
        assertTrue(history.canUndo)
        assertFalse(history.canRedo)

        val gained = history.record(setClipGain(history.current, 0, 0, -6f))
        assertEquals(-6f, gained.tracks[0].clips[0].gainDb, 0.001f)
        assertEquals(2, history.undoDepth)

        val undone = history.undo()
        assertEquals(300L, undone?.tracks?.get(0)?.clips?.get(0)?.offsetMs)
        assertEquals(0f, undone?.tracks?.get(0)?.clips?.get(0)?.gainDb ?: 1f, 0.001f)
        assertTrue(history.canRedo)
        assertEquals(300L, history.current.tracks[0].clips[0].offsetMs)

        val redone = history.redo()
        assertEquals(-6f, redone?.tracks?.get(0)?.clips?.get(0)?.gainDb ?: 1f, 0.001f)
        assertEquals(300L, history.current.tracks[0].clips[0].offsetMs)
        assertFalse(history.canRedo)

        history.undo()
        val branched = history.record(setClipFade(history.current, 0, 0, 50, 75))
        assertEquals(50L, branched.tracks[0].clips[0].fadeInMs)
        assertEquals(75L, branched.tracks[0].clips[0].fadeOutMs)
        assertFalse(history.canRedo)

        val snapshot = history.snapshot()
        assertEquals(history.current, MultitrackSession.fromJson(snapshot))
    }

    @Test
    fun timelineHistoryIsCappedAtFiftySnapshots() {
        val initial = editSession()
        val history = TimelineHistory(initial)
        repeat(55) { index ->
            val step = index + 1
            history.record(moveClip(history.current, 0, 0, step * 10L))
        }
        assertEquals(50, history.undoDepth)
        assertEquals(TimelineHistory.MAX_ENTRIES, history.undoDepth)
        assertEquals(550L, history.current.tracks[0].clips[0].offsetMs)

        var undoCount = 0
        while (history.undo() != null) undoCount++
        assertEquals(50, undoCount)
        assertEquals(50L, history.current.tracks[0].clips[0].offsetMs)
        assertFalse(history.canUndo)
        assertTrue(history.canRedo)

        history.reset(initial)
        assertFalse(history.canUndo)
        assertFalse(history.canRedo)
        assertEquals(initial, history.current)
        val noOp = history.record(initial.copy())
        assertSame(history.current, noOp)
        assertFalse(history.canUndo)
    }
}
