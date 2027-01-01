package com.soundgiraffe.app

import com.soundgiraffe.app.data.AudioEffects
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AudioEffectsTest {
    @Test
    fun eqPresetsAndCustomBandsAreCachedWithoutSession() {
        val effects = AudioEffects()
        assertEquals(AudioEffects.EQ_BAND_COUNT, effects.eqBandsMb.size)
        assertEquals("Flat", effects.eqPreset)

        effects.applyEqPreset("rock")
        assertEquals("Rock", effects.eqPreset)
        assertArrayEquals(
            intArrayOf(500, 300, -100, -200, 100, 300, 500, 500, 500, 400),
            effects.eqBandsMb,
        )

        effects.setEqBand(0, 2500)
        assertEquals(1500, effects.eqBandsMb[0])
        assertEquals("Custom", effects.eqPreset)

        effects.setEqBand(42, 900)
        assertEquals(1500, effects.eqBandsMb[0])

        effects.restoreEqBands(intArrayOf(-1200, 600), "Custom")
        assertEquals(-1200, effects.eqBandsMb[0])
        assertEquals(600, effects.eqBandsMb[1])
        assertEquals(0, effects.eqBandsMb[9])
        assertEquals("Custom", effects.eqPreset)

        effects.applyEqPreset("not-a-preset")
        assertEquals("Flat", effects.eqPreset)
        assertArrayEquals(IntArray(10), effects.eqBandsMb)
    }

    @Test
    fun bassPreampNormalizationAndLoudnessGainClampAndCombine() {
        val effects = AudioEffects()
        effects.setBassBoost(-10)
        assertEquals(0, effects.bassBoostStrength)
        effects.setBassBoost(5000)
        assertEquals(1000, effects.bassBoostStrength)

        effects.setPreampDb(3f)
        assertEquals(3f, effects.preampDb, 0.001f)
        assertEquals(300, effects.loudnessTargetMb)

        effects.setLoudnessGain(500)
        assertEquals(800, effects.loudnessTargetMb)

        effects.setNormalization(true)
        assertTrue(effects.normalization)
        assertEquals(3800, effects.loudnessTargetMb)

        effects.setPreampDb(99f)
        assertEquals(AudioEffects.MAX_PREAMP_DB, effects.preampDb, 0.001f)
        effects.setPreampDb(Float.NaN)
        assertEquals(0f, effects.preampDb, 0.001f)
        assertEquals(3500, effects.loudnessTargetMb)

        effects.setLoudnessGain(99_999)
        assertEquals(AudioEffects.MAX_LOUDNESS_GAIN_MB, effects.loudnessGainMb)
        assertEquals(15000, effects.loudnessTargetMb)

        effects.setNormalization(false)
        effects.setLoudnessGain(-99_999)
        assertEquals(AudioEffects.MIN_LOUDNESS_GAIN_MB, effects.loudnessGainMb)
        assertEquals(-1500, effects.loudnessTargetMb)
        effects.setNormalization(true)
        assertEquals(1500, effects.loudnessTargetMb)

        assertEquals(-2700, AudioEffects.computeLoudnessGainMb(-12f, -1500, false))
        assertEquals(1200, AudioEffects.computeLoudnessGainMb(12f, 0, false))
        assertEquals(4200, AudioEffects.computeLoudnessGainMb(12f, 0, true))
    }

    @Test
    fun reverbPresetNamesAndNumbers() {
        assertEquals(AudioEffects.REVERB_NONE, AudioEffects.reverbPresetId("None"))
        assertEquals(AudioEffects.REVERB_SMALL_ROOM, AudioEffects.reverbPresetId("small room"))
        assertEquals(AudioEffects.REVERB_LARGE_HALL, AudioEffects.reverbPresetId("Large_Hall"))
        assertEquals(AudioEffects.REVERB_PLATE, AudioEffects.reverbPresetId("plate"))
        assertEquals(AudioEffects.REVERB_NONE, AudioEffects.reverbPresetId("unknown"))
        assertEquals("Medium Hall", AudioEffects.reverbPresetName(AudioEffects.REVERB_MEDIUM_HALL))

        val effects = AudioEffects()
        effects.setReverbPreset("Small Room")
        assertEquals("Small Room", effects.reverbPreset)
        assertEquals(AudioEffects.REVERB_SMALL_ROOM, effects.reverbPresetNumber)
        effects.setReverbPreset(99)
        assertEquals("Plate", effects.reverbPreset)
        effects.setReverbPreset(-5)
        assertEquals("None", effects.reverbPreset)
        effects.setReverbPreset("medium hall")
        assertEquals("Medium Hall", effects.reverbPreset)
    }

    @Test
    fun compressorThresholdRatioAndEnabledClamp() {
        val effects = AudioEffects()
        assertFalse(effects.compressorEnabled)
        assertEquals(AudioEffects.DEFAULT_COMPRESSOR_THRESHOLD_DB, effects.compressorThresholdDb, 0.001f)
        assertEquals(AudioEffects.DEFAULT_COMPRESSOR_RATIO, effects.compressorRatio, 0.001f)

        effects.setCompressorThresholdDb(-200f)
        assertEquals(AudioEffects.MIN_COMPRESSOR_THRESHOLD_DB, effects.compressorThresholdDb, 0.001f)
        effects.setCompressorThresholdDb(30f)
        assertEquals(AudioEffects.MAX_COMPRESSOR_THRESHOLD_DB, effects.compressorThresholdDb, 0.001f)
        effects.setCompressorThresholdDb(Float.NaN)
        assertEquals(AudioEffects.DEFAULT_COMPRESSOR_THRESHOLD_DB, effects.compressorThresholdDb, 0.001f)

        effects.setCompressorRatio(0f)
        assertEquals(AudioEffects.MIN_COMPRESSOR_RATIO, effects.compressorRatio, 0.001f)
        effects.setCompressorRatio(99f)
        assertEquals(AudioEffects.MAX_COMPRESSOR_RATIO, effects.compressorRatio, 0.001f)

        effects.setCompressor(thresholdDb = -22f, ratio = 4.5f, enabled = true)
        assertTrue(effects.compressorEnabled)
        assertEquals(-22f, effects.compressorThresholdDb, 0.001f)
        assertEquals(4.5f, effects.compressorRatio, 0.001f)
    }

    @Test
    fun balanceCrossfadeVirtualizerAndZeroSessionAreSafe() {
        val effects = AudioEffects()
        effects.setBalance(-4f)
        assertEquals(-1f, effects.balance, 0.001f)
        effects.setBalance(0.35f)
        assertEquals(0.35f, effects.balance, 0.001f)
        effects.setBalance(Float.POSITIVE_INFINITY)
        assertEquals(0f, effects.balance, 0.001f)

        effects.setCrossfadeSecs(99)
        assertEquals(AudioEffects.MAX_CROSSFADE_SECS, effects.crossfadeSecs)
        effects.setCrossfadeSecs(-3)
        assertEquals(0, effects.crossfadeSecs)

        effects.setVirtualizerStrength(2000)
        assertEquals(AudioEffects.MAX_VIRTUALIZER_STRENGTH, effects.virtualizerStrength)

        assertFalse(effects.isAttached)
        assertFalse(effects.attach(0))
        assertFalse(effects.isAttached)
        effects.release()
        assertTrue(effects.status.contains("session=0"))
    }
}
