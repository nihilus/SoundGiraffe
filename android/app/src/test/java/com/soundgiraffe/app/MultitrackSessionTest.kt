package com.soundgiraffe.app

import com.soundgiraffe.app.data.DecodedAudio
import com.soundgiraffe.app.data.MultitrackSession
import com.soundgiraffe.app.data.OfflineAudioEditor
import com.soundgiraffe.app.data.TrackClip
import com.soundgiraffe.app.data.TrackLane
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sqrt

class MultitrackSessionTest {
    private fun assertClose(expected: Float, actual: Float, tolerance: Float = 1e-4f) {
        assertTrue(
            "expected $expected but was $actual (tolerance $tolerance)",
            abs(expected - actual) <= tolerance,
        )
    }

    @Test
    fun sessionJsonSaveAndLoadRoundTrip() {
        val dir = Files.createTempDirectory("sg-multitrack").toFile()
        try {
            val lead = TrackLane(
                id = "t1",
                name = "Lead",
                color = "#ff8800",
                muted = false,
                solo = false,
                gainDb = -2.5f,
                pan = 0.25f,
                clips = listOf(
                    TrackClip(
                        path = "/audio/lead.wav",
                        offsetMs = 500,
                        startMs = 100,
                        endMs = 2_400,
                        gainDb = -3f,
                    ),
                ),
            )
            val drums = TrackLane(
                id = "t2",
                name = "Drums",
                muted = true,
                solo = true,
                gainDb = 1f,
                pan = -0.5f,
                clips = listOf(TrackClip(path = "/audio/drums.wav")),
            )
            val session = MultitrackSession.new("Studio Take").copy(
                sampleRate = 48_000,
                masterGainDb = -1.5f,
                loopStartMs = 1_000,
                loopEndMs = 8_000,
                tracks = listOf(lead, drums),
            )
            assertEquals("soundgiraffe-multitrack", session.format)
            assertEquals(1, session.version)

            val json = session.toJson()
            assertTrue(json.contains("\"format\": \"soundgiraffe-multitrack\""))
            assertTrue(json.contains("\"master_gain_db\""))
            assertTrue(json.contains("\"loop_start_ms\""))
            assertEquals(session, MultitrackSession.fromJson(json))

            val path = File(dir, "sessions/Studio Take.sgsession")
            val saved = session.save(path)
            assertEquals(path, saved)
            assertTrue(path.isFile)
            assertEquals(session, MultitrackSession.load(path))
            assertEquals(session, MultitrackSession.load(path.path))

            val future = session.copy(version = 2)
            val futurePath = File(dir, "future.sgsession")
            future.save(futurePath)
            val versionError = assertThrows(IllegalArgumentException::class.java) {
                MultitrackSession.load(futurePath)
            }
            assertTrue(versionError.message.orEmpty().contains("version"))

            val otherFormat = session.copy(format = "other-app")
            val formatPath = File(dir, "other.sgsession")
            otherFormat.save(formatPath)
            val formatError = assertThrows(IllegalArgumentException::class.java) {
                MultitrackSession.load(formatPath)
            }
            assertTrue(formatError.message.orEmpty().contains("format"))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun fromJsonReadsDesktopMasterFxAndAltAliases() {
        val json = """
            {
              "format": "soundgiraffe-multitrack",
              "version": 1,
              "name": "Desktop",
              "sample_rate": 44100,
              "loop_start_ms": 100,
              "loop_end_ms": 2000,
              "tracks": [
                {
                  "id": "a", "name": "A", "gain_db": 0.0, "pan": 0.0,
                  "clips": [
                    {"path": "/x.wav", "offset_ms": 10, "start_ms": 0, "gain_db": 0.0}
                  ]
                }
              ],
              "master_fx": {"channel_gain_db": -3.0}
            }
        """.trimIndent()
        val session = MultitrackSession.fromJson(json)
        assertEquals("Desktop", session.name)
        assertEquals(-3f, session.masterGainDb, 0.001f)
        assertEquals(null, session.tracks.single().clips.single().endMs)
    }

    @Test
    fun activeTracksFollowMuteAndSoloRules() {
        val session = MultitrackSession.new("Rules").copy(
            tracks = listOf(
                TrackLane("a", "A"),
                TrackLane("b", "B", muted = true),
                TrackLane("c", "C", solo = true),
                TrackLane("d", "D", solo = true, muted = true),
            ),
        )
        assertEquals(listOf("C"), session.activeTracks().map { it.name })
        val aSolo = session.copy(
            tracks = session.tracks.mapIndexed { index, lane ->
                if (index == 0) lane.copy(solo = true) else lane
            },
        )
        assertEquals(listOf("A", "C"), aSolo.activeTracks().map { it.name })
        val bUnmuted = session.copy(
            tracks = session.tracks.mapIndexed { index, lane ->
                if (index == 1) lane.copy(muted = false) else lane
            },
        )
        assertEquals(listOf("C"), bUnmuted.activeTracks().map { it.name })
    }

    @Test
    fun mixdownPlacesClipsAndAppliesGainAndPan() {
        val mono = DecodedAudio(FloatArray(24) { 0.5f }, 1, 8_000)
        val stereo = DecodedAudio(
            FloatArray(32) { index -> if (index % 2 == 0) 0.25f else -0.125f },
            2,
            8_000,
        )
        val session = MultitrackSession.new("Placement").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Mono",
                    gainDb = -3f,
                    pan = -1f,
                    clips = listOf(
                        TrackClip(path = "/audio/mono.wav", offsetMs = 10, gainDb = -3f),
                    ),
                ),
                TrackLane(
                    id = "t2",
                    name = "Stereo",
                    gainDb = 0f,
                    pan = 1f,
                    clips = listOf(
                        TrackClip(path = "/audio/stereo.wav", offsetMs = 20, gainDb = 6f),
                    ),
                ),
            ),
        )
        assertEquals(22L, session.durationMs(mapOf("/audio/mono.wav" to mono, "/audio/stereo.wav" to stereo)))
        val mix = session.mixdown(mapOf("/audio/mono.wav" to mono, "/audio/stereo.wav" to stereo))
        assertEquals(176 * 2, mix.size)

        val expectedLeft = 0.5f * 10f.pow(-6f / 20f) * sqrt(2f)
        val expectedRight = -0.125f * 10f.pow(6f / 20f) * sqrt(2f)
        for (frame in 0 until 176) {
            val left = mix[frame * 2]
            val right = mix[frame * 2 + 1]
            when {
                frame in 80 until 104 -> {
                    assertClose(expectedLeft, left)
                    assertClose(0f, right, 1e-5f)
                }
                frame in 160 until 176 -> {
                    assertClose(0f, left, 1e-5f)
                    assertClose(expectedRight, right)
                }
                else -> {
                    assertClose(0f, left, 1e-5f)
                    assertClose(0f, right, 1e-5f)
                }
            }
        }
    }

    @Test
    fun mixdownTrimsAndResamplesMonoToCentre() {
        val source = DecodedAudio(FloatArray(16) { 0.25f }, 1, 8_000)
        val session = MultitrackSession.new("Trim").copy(
            sampleRate = 16_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Constant",
                    clips = listOf(
                        TrackClip(
                            path = "/audio/constant.wav",
                            offsetMs = 5,
                            startMs = 0,
                            endMs = 1,
                        ),
                    ),
                ),
            ),
        )
        assertEquals(6L, session.durationMs(mapOf("/audio/constant.wav" to source)))
        val mix = session.mixdown(mapOf("/audio/constant.wav" to source))
        assertEquals(96 * 2, mix.size)
        for (frame in 0 until 96) {
            val left = mix[frame * 2]
            val right = mix[frame * 2 + 1]
            if (frame in 80 until 96) {
                assertClose(0.25f, left)
                assertClose(0.25f, right)
            } else {
                assertClose(0f, left, 1e-5f)
                assertClose(0f, right, 1e-5f)
            }
        }
    }

    @Test
    fun mixdownAppliesMuteSoloMasterGainAndSoftLimiter() {
        val hot = DecodedAudio(FloatArray(8) { 0.5f }, 1, 8_000)
        val quiet = DecodedAudio(FloatArray(8) { -0.5f }, 1, 8_000)
        val clips = mapOf("/audio/hot.wav" to hot, "/audio/quiet.wav" to quiet)
        val base = MultitrackSession.new("Levels").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "a",
                    name = "Hot",
                    gainDb = 12f,
                    clips = listOf(TrackClip(path = "/audio/hot.wav")),
                ),
                TrackLane(
                    id = "b",
                    name = "Quiet",
                    clips = listOf(TrackClip(path = "/audio/quiet.wav")),
                ),
            ),
        )
        val hotMix = base.mixdown(clips)
        assertTrue(hotMix[0] > 0.85f && hotMix[0] <= 1f)
        assertClose(hotMix[0], hotMix[1], 0.0001f)

        val muted = base.copy(tracks = base.tracks.mapIndexed { index, lane ->
            if (index == 0) lane.copy(muted = true) else lane
        })
        val mutedMix = muted.mixdown(clips)
        assertClose(-0.5f, mutedMix[0])
        assertClose(-0.5f, mutedMix[1])

        val soloed = base.copy(tracks = base.tracks.mapIndexed { index, lane ->
            if (index == 1) lane.copy(solo = true) else lane
        })
        val soloMix = soloed.mixdown(clips)
        assertClose(-0.5f, soloMix[0])

        val mastered = soloed.copy(masterGainDb = -6f)
        val masterMix = mastered.mixdown(clips)
        assertClose(-0.5f * 10f.pow(-6f / 20f), masterMix[0])
    }

    @Test
    fun mixdownEnforcesDurationBufferBoundsAndMissingClip() {
        val source = DecodedAudio(FloatArray(8) { 0.25f }, 1, 8_000)
        val longSession = MultitrackSession.new("Too Long").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Long",
                    clips = listOf(
                        TrackClip(
                            path = "/audio/unused.wav",
                            offsetMs = MultitrackSession.MAX_MIXDOWN_MS + 1,
                            endMs = 1,
                        ),
                    ),
                ),
            ),
        )
        val durationError = assertThrows(IllegalArgumentException::class.java) {
            longSession.mixdown(emptyMap())
        }
        assertTrue(durationError.message.orEmpty().contains("duration"))

        val heavySession = MultitrackSession.new("Too Big").copy(
            sampleRate = 44_100,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Heavy",
                    clips = listOf(
                        TrackClip(
                            path = "/audio/unused.wav",
                            offsetMs = 400_000,
                            endMs = 1,
                        ),
                    ),
                ),
            ),
        )
        val bufferError = assertThrows(IllegalArgumentException::class.java) {
            heavySession.mixdown(mapOf("/audio/unused.wav" to source))
        }
        assertTrue(bufferError.message.orEmpty().contains("limit"))

        val missingSession = MultitrackSession.new("Missing").copy(
            sampleRate = 8_000,
            tracks = listOf(
                TrackLane(
                    id = "t1",
                    name = "Vocal",
                    clips = listOf(TrackClip(path = "/audio/does-not-exist.wav")),
                ),
            ),
        )
        val missingError = assertThrows(IllegalArgumentException::class.java) {
            missingSession.mixdown(emptyMap())
        }
        assertTrue(missingError.message.orEmpty().contains("Vocal"))
        assertTrue(missingError.message.orEmpty().contains("does-not-exist.wav"))
    }

    @Test
    fun exportWavWritesStereoPcm24Mixdown() {
        val dir = Files.createTempDirectory("sg-mixdown").toFile()
        try {
            val source = DecodedAudio(FloatArray(16) { 0.25f }, 1, 8_000)
            val session = MultitrackSession.new("Export").copy(
                sampleRate = 8_000,
                tracks = listOf(
                    TrackLane(
                        id = "t1",
                        name = "Mono",
                        clips = listOf(TrackClip(path = "/audio/mono.wav", offsetMs = 2)),
                    ),
                ),
            )
            val out = File(dir, "nested/mix.wav")
            val written = session.exportWav(mapOf("/audio/mono.wav" to source), out)
            assertEquals(out, written)
            assertTrue(out.isFile)
            val bytes = out.readBytes()
            val bits = (bytes[34].toInt() and 0xFF) or ((bytes[35].toInt() and 0xFF) shl 8)
            assertEquals(24, bits)
            val decoded = OfflineAudioEditor.decodeWav(bytes)
            assertEquals(2, decoded.channels)
            assertEquals(8_000, decoded.sampleRate)
            val frames = decoded.frames
            assertTrue(frames >= 18)
            assertEquals(0.25f, decoded.samples[(2 * 8) * 2], 1e-4f)
            assertEquals(0.25f, decoded.samples[(2 * 8) * 2 + 1], 1e-4f)
            assertFalse(out.readBytes().isEmpty())
        } finally {
            dir.deleteRecursively()
        }
    }
}
