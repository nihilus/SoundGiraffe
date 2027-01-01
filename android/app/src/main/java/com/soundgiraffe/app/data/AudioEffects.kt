package com.soundgiraffe.app.data

import android.content.SharedPreferences
import android.media.audiofx.AudioEffect
import android.media.audiofx.BassBoost
import android.media.audiofx.DynamicsProcessing
import android.media.audiofx.Equalizer
import android.media.audiofx.LoudnessEnhancer
import android.media.audiofx.PresetReverb
import android.media.audiofx.Virtualizer
import android.os.Build
import org.json.JSONArray
import kotlin.math.roundToInt

/** Controller for the Android AudioFX effects attached to one playback session.
 *
 *  All setters cache their value even when no session is attached so settings can
 *  be restored before ExoPlayer reports its audio session ID. Effect creation and
 *  parameter updates are guarded because many devices lack some effects or reject
 *  enabling them for an application session.
 */
@Suppress("DEPRECATION")
class AudioEffects {
    private var equalizer: Equalizer? = null
    private var bassBoost: BassBoost? = null
    private var loudnessEnhancer: LoudnessEnhancer? = null
    private var presetReverb: PresetReverb? = null
    private var dynamicsProcessing: DynamicsProcessing? = null
    private var virtualizer: Virtualizer? = null

    private var sessionId: Int = 0
    private var eqBandsMbValue: IntArray = IntArray(EQ_BAND_COUNT)
    private var eqPresetName: String = "Flat"
    private var bassBoostValue: Int = 0
    private var preampDbValue: Float = 0f
    private var loudnessGainMbValue: Int = 0
    private var reverbPresetValue: Int = REVERB_NONE
    private var compressorEnabledValue: Boolean = false
    private var compressorThresholdDbValue: Float = DEFAULT_COMPRESSOR_THRESHOLD_DB
    private var compressorRatioValue: Float = DEFAULT_COMPRESSOR_RATIO
    private var balanceValue: Float = 0f
    private var virtualizerStrengthValue: Int = 0

    var crossfadeSecs: Int = 0
        private set

    var normalization: Boolean = false
        private set

    val normalize: Boolean get() = normalization

    val attachedSessionId: Int @Synchronized get() = sessionId

    val isAttached: Boolean @Synchronized get() = sessionId > 0

    val eqBandsMb: IntArray @Synchronized get() = eqBandsMbValue.copyOf()

    val eqPreset: String @Synchronized get() = eqPresetName

    val bassBoostStrength: Int @Synchronized get() = bassBoostValue

    val preampDb: Float @Synchronized get() = preampDbValue

    val loudnessGainMb: Int @Synchronized get() = loudnessGainMbValue

    val loudnessGain: Int get() = loudnessGainMb

    val loudnessTargetMb: Int
        @Synchronized get() = computeLoudnessGainMb(preampDbValue, loudnessGainMbValue, normalization)

    val reverbPreset: String @Synchronized get() = reverbPresetName(reverbPresetValue)

    val reverbPresetNumber: Int @Synchronized get() = reverbPresetValue

    val compressorEnabled: Boolean @Synchronized get() = compressorEnabledValue

    val compressorThresholdDb: Float @Synchronized get() = compressorThresholdDbValue

    val compressorRatio: Float @Synchronized get() = compressorRatioValue

    val balance: Float @Synchronized get() = balanceValue

    val virtualizerStrength: Int @Synchronized get() = virtualizerStrengthValue

    val status: String
        @Synchronized get() = buildString {
            append("session=").append(sessionId)
            append(" eq=").append(if (equalizer != null) "on" else "off")
            append(" bass=").append(if (bassBoost != null) "on" else "off")
            append(" loudness=").append(if (loudnessEnhancer != null) "on" else "off")
            append(" reverb=").append(if (presetReverb != null) "on" else "off")
            append(" dynamics=").append(if (dynamicsProcessing != null) "on" else "off")
            append(" virtualizer=").append(if (virtualizer != null) "on" else "off")
        }

    /** Attaches a fresh set of effects to [audioSessionId] and reapplies cached settings. */
    @Synchronized
    fun attach(audioSessionId: Int): Boolean {
        if (audioSessionId <= 0) {
            releaseLocked()
            return false
        }
        if (sessionId == audioSessionId && hasAnyEffectLocked()) {
            applyAllLocked()
            return true
        }
        releaseLocked()
        sessionId = audioSessionId
        equalizer = createEffect({ Equalizer(0, audioSessionId) }) { it.enabled = true }
        bassBoost = createEffect({ BassBoost(0, audioSessionId) }) { it.enabled = true }
        loudnessEnhancer = createEffect({ LoudnessEnhancer(audioSessionId) }) { it.enabled = false }
        presetReverb = createEffect({ PresetReverb(0, audioSessionId) }) {
            it.setPreset(REVERB_NONE.toShort())
            it.enabled = false
        }
        virtualizer = createEffect({ Virtualizer(0, audioSessionId) }) {
            it.setStrength(0)
            it.enabled = false
        }
        if (Build.VERSION.SDK_INT >= 28) {
            dynamicsProcessing = createDynamicsProcessing(audioSessionId)
        }
        applyAllLocked()
        if (!hasAnyEffectLocked()) {
            releaseLocked()
            return false
        }
        return true
    }

    @Synchronized
    fun release() {
        releaseLocked()
    }

    @Synchronized
    fun setEqBand(band: Int, levelMb: Int) {
        if (band !in 0 until EQ_BAND_COUNT) return
        eqBandsMbValue[band] = levelMb.coerceIn(MIN_BAND_LEVEL_MB, MAX_BAND_LEVEL_MB)
        eqPresetName = "Custom"
        applyEqualizerLocked()
    }

    @Synchronized
    fun applyEqPreset(name: String) {
        val preset = eqPresetDefinition(name) ?: eqPresetDefinitions.first()
        for (band in 0 until EQ_BAND_COUNT) {
            val db = preset.second.getOrElse(band) { 0 }
            eqBandsMbValue[band] = (db * 100).coerceIn(MIN_BAND_LEVEL_MB, MAX_BAND_LEVEL_MB)
        }
        eqPresetName = preset.first
        applyEqualizerLocked()
    }

    @Synchronized
    fun setEqPreset(name: String) = applyEqPreset(name)

    @Synchronized
    fun restoreEqBands(levelsMb: IntArray, presetLabel: String = "Custom") {
        eqBandsMbValue = IntArray(EQ_BAND_COUNT) { band ->
            levelsMb.getOrElse(band) { 0 }.coerceIn(MIN_BAND_LEVEL_MB, MAX_BAND_LEVEL_MB)
        }
        eqPresetName = presetLabel
        applyEqualizerLocked()
    }

    @Synchronized
    fun setBassBoost(strength: Int) {
        bassBoostValue = strength.coerceIn(0, MAX_BASS_BOOST)
        applyBassLocked()
    }

    @Synchronized
    fun setPreampDb(db: Float) {
        preampDbValue = if (db.isFinite()) db.coerceIn(MIN_PREAMP_DB, MAX_PREAMP_DB) else 0f
        applyLoudnessLocked()
    }

    @Synchronized
    fun setLoudnessGain(gainMb: Int) {
        loudnessGainMbValue = gainMb.coerceIn(MIN_LOUDNESS_GAIN_MB, MAX_LOUDNESS_GAIN_MB)
        applyLoudnessLocked()
    }

    fun setLoudnessGain(gainMb: Float) = setLoudnessGain(gainMb.roundToInt())

    @Synchronized
    fun setNormalization(enabled: Boolean) {
        normalization = enabled
        applyLoudnessLocked()
    }

    fun setNormalize(enabled: Boolean) = setNormalization(enabled)

    @Synchronized
    fun setReverbPreset(name: String) {
        setReverbPresetIdLocked(reverbPresetId(name))
    }

    @Synchronized
    fun setReverbPreset(preset: Int) {
        setReverbPresetIdLocked(preset.coerceIn(REVERB_NONE, REVERB_PLATE))
    }

    private fun setReverbPresetIdLocked(preset: Int) {
        reverbPresetValue = preset.coerceIn(REVERB_NONE, REVERB_PLATE)
        applyReverbLocked()
    }

    @Synchronized
    fun setCompressorEnabled(enabled: Boolean) {
        compressorEnabledValue = enabled
        applyCompressorLocked()
    }

    @Synchronized
    fun setCompressorThresholdDb(db: Float) {
        compressorThresholdDbValue = if (db.isFinite()) {
            db.coerceIn(MIN_COMPRESSOR_THRESHOLD_DB, MAX_COMPRESSOR_THRESHOLD_DB)
        } else {
            DEFAULT_COMPRESSOR_THRESHOLD_DB
        }
        applyCompressorLocked()
    }

    @Synchronized
    fun setCompressorRatio(ratio: Float) {
        compressorRatioValue = if (ratio.isFinite()) {
            ratio.coerceIn(MIN_COMPRESSOR_RATIO, MAX_COMPRESSOR_RATIO)
        } else {
            DEFAULT_COMPRESSOR_RATIO
        }
        applyCompressorLocked()
    }

    fun setCompressor(thresholdDb: Float, ratio: Float) {
        setCompressorThresholdDb(thresholdDb)
        setCompressorRatio(ratio)
    }

    fun setCompressor(thresholdDb: Float, ratio: Float, enabled: Boolean) {
        setCompressorEnabled(enabled)
        setCompressorThresholdDb(thresholdDb)
        setCompressorRatio(ratio)
    }

    @Synchronized
    fun setBalance(balance: Float) {
        balanceValue = if (balance.isFinite()) balance.coerceIn(-1f, 1f) else 0f
    }

    fun setCrossfadeSecs(seconds: Int) {
        crossfadeSecs = seconds.coerceIn(0, MAX_CROSSFADE_SECS)
    }

    @Synchronized
    fun setVirtualizerStrength(strength: Int) {
        virtualizerStrengthValue = strength.coerceIn(0, MAX_VIRTUALIZER_STRENGTH)
        applyVirtualizerLocked()
    }

    private fun createDynamicsProcessing(audioSessionId: Int): DynamicsProcessing? {
        if (Build.VERSION.SDK_INT < 28) return null
        var created: DynamicsProcessing? = null
        return try {
            val effect = DynamicsProcessing(0, audioSessionId, buildDynamicsConfig())
            created = effect
            effect.enabled = true
            created = null
            effect
        } catch (_: Exception) {
            releaseQuietly(created)
            null
        } catch (_: LinkageError) {
            releaseQuietly(created)
            null
        }
    }

    private fun buildDynamicsConfig(): DynamicsProcessing.Config {
        val mbc = DynamicsProcessing.Mbc(true, compressorEnabledValue, 1)
        mbc.setBand(0, buildMbcBand())
        val limiter = DynamicsProcessing.Limiter(true, true, 0, 1f, 50f, 10f, 0.95f, 0f)
        return DynamicsProcessing.Config.Builder(
            DynamicsProcessing.VARIANT_FAVOR_TIME_RESOLUTION,
            2,
            false,
            0,
            true,
            1,
            false,
            0,
            true,
        ).setMbcAllChannelsTo(mbc)
            .setLimiterAllChannelsTo(limiter)
            .build()
    }

    private fun buildMbcBand(): DynamicsProcessing.MbcBand =
        DynamicsProcessing.MbcBand(
            compressorEnabledValue,
            MBC_CUTOFF_HZ,
            COMPRESSOR_ATTACK_MS,
            COMPRESSOR_RELEASE_MS,
            compressorRatioValue,
            compressorThresholdDbValue,
            COMPRESSOR_KNEE_DB,
            MBC_NOISE_GATE_DB,
            MBC_EXPANDER_RATIO,
            0f,
            0f,
        )

    private fun applyAllLocked() {
        applyEqualizerLocked()
        applyBassLocked()
        applyLoudnessLocked()
        applyReverbLocked()
        applyCompressorLocked()
        applyVirtualizerLocked()
    }

    private fun applyEqualizerLocked() {
        val eq = equalizer ?: return
        try {
            val range = eq.bandLevelRange
            val min = range?.getOrNull(0)?.toInt() ?: MIN_BAND_LEVEL_MB
            val max = range?.getOrNull(1)?.toInt() ?: MAX_BAND_LEVEL_MB
            val bands = eq.numberOfBands.toInt().coerceAtLeast(0)
            for (band in 0 until minOf(bands, eqBandsMbValue.size)) {
                eq.setBandLevel(
                    band.toShort(),
                    eqBandsMbValue[band].coerceIn(min, max).toShort(),
                )
            }
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun applyBassLocked() {
        val effect = bassBoost ?: return
        try {
            effect.setStrength(bassBoostValue.toShort())
            effect.enabled = true
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun applyLoudnessLocked() {
        val effect = loudnessEnhancer ?: return
        try {
            val target = loudnessTargetMb
            effect.setTargetGain(target)
            effect.enabled = target != 0
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun applyReverbLocked() {
        val effect = presetReverb ?: return
        try {
            effect.setPreset(reverbPresetValue.toShort())
            effect.enabled = reverbPresetValue != REVERB_NONE
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun applyCompressorLocked() {
        val effect = dynamicsProcessing ?: return
        if (Build.VERSION.SDK_INT < 28) return
        try {
            val mbc = DynamicsProcessing.Mbc(true, compressorEnabledValue, 1)
            mbc.setBand(0, buildMbcBand())
            effect.setMbcAllChannelsTo(mbc)
            effect.enabled = true
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun applyVirtualizerLocked() {
        val effect = virtualizer ?: return
        try {
            effect.setStrength(virtualizerStrengthValue.toShort())
            effect.enabled = virtualizerStrengthValue > 0
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    private fun releaseLocked() {
        releaseQuietly(equalizer)
        releaseQuietly(bassBoost)
        releaseQuietly(loudnessEnhancer)
        releaseQuietly(presetReverb)
        releaseQuietly(dynamicsProcessing)
        releaseQuietly(virtualizer)
        equalizer = null
        bassBoost = null
        loudnessEnhancer = null
        presetReverb = null
        dynamicsProcessing = null
        virtualizer = null
        sessionId = 0
    }

    private fun hasAnyEffectLocked(): Boolean =
        equalizer != null || bassBoost != null || loudnessEnhancer != null ||
            presetReverb != null || dynamicsProcessing != null || virtualizer != null

    private inline fun <T : AudioEffect> createEffect(
        create: () -> T,
        configure: (T) -> Unit,
    ): T? {
        var effect: T? = null
        return try {
            val created = create()
            effect = created
            configure(created)
            effect = null
            created
        } catch (_: Exception) {
            releaseQuietly(effect)
            null
        } catch (_: LinkageError) {
            releaseQuietly(effect)
            null
        }
    }

    private fun releaseQuietly(effect: AudioEffect?) {
        if (effect == null) return
        try {
            effect.enabled = false
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
        try {
            effect.release()
        } catch (_: Exception) {
        } catch (_: LinkageError) {
        }
    }

    companion object {
        const val PREFS_NAME = "soundgiraffe"
        const val PREF_EQ_BANDS = "mixer_eq_bands"
        const val PREF_EQ_PRESET = "mixer_eq_preset"
        const val PREF_BASS_BOOST = "mixer_bass_boost"
        const val PREF_NORMALIZE = "mixer_normalize"
        const val PREF_CROSSFADE_SEC = "mixer_crossfade_sec"
        const val PREF_MASTER_VOLUME = "mixer_master_volume"
        const val PREF_PREAMP_DB = "mixer_preamp_db"
        const val PREF_LOUDNESS_GAIN_MB = "mixer_loudness_gain_mb"
        const val PREF_REVERB_PRESET = "mixer_reverb_preset"
        const val PREF_COMPRESSOR_ENABLED = "mixer_compressor_enabled"
        const val PREF_COMPRESSOR_THRESHOLD_DB = "mixer_compressor_threshold_db"
        const val PREF_COMPRESSOR_RATIO = "mixer_compressor_ratio"
        const val PREF_BALANCE = "mixer_balance"
        const val PREF_VIRTUALIZER_STRENGTH = "mixer_virtualizer_strength"

        const val EQ_BAND_COUNT = 10
        const val MIN_BAND_LEVEL_MB = -1500
        const val MAX_BAND_LEVEL_MB = 1500
        const val MAX_BASS_BOOST = 1000
        const val MIN_PREAMP_DB = -12f
        const val MAX_PREAMP_DB = 12f
        const val MIN_LOUDNESS_GAIN_MB = -1500
        const val MAX_LOUDNESS_GAIN_MB = 12000
        const val NORMALIZATION_GAIN_MB = 3000
        const val DEFAULT_COMPRESSOR_THRESHOLD_DB = -18f
        const val DEFAULT_COMPRESSOR_RATIO = 3f
        const val MIN_COMPRESSOR_THRESHOLD_DB = -60f
        const val MAX_COMPRESSOR_THRESHOLD_DB = 0f
        const val MIN_COMPRESSOR_RATIO = 1f
        const val MAX_COMPRESSOR_RATIO = 20f
        const val MAX_CROSSFADE_SECS = 12
        const val MAX_VIRTUALIZER_STRENGTH = 1000

        const val REVERB_NONE = 0
        const val REVERB_SMALL_ROOM = 1
        const val REVERB_MEDIUM_ROOM = 2
        const val REVERB_LARGE_ROOM = 3
        const val REVERB_MEDIUM_HALL = 4
        const val REVERB_LARGE_HALL = 5
        const val REVERB_PLATE = 6

        private const val MBC_CUTOFF_HZ = 20_000f
        private const val COMPRESSOR_ATTACK_MS = 5f
        private const val COMPRESSOR_RELEASE_MS = 120f
        private const val COMPRESSOR_KNEE_DB = 6f
        private const val MBC_NOISE_GATE_DB = -80f
        private const val MBC_EXPANDER_RATIO = 1f

        private val eqPresetDefinitions: List<Pair<String, IntArray>> = listOf(
            "Flat" to intArrayOf(0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
            "Rock" to intArrayOf(5, 3, -1, -2, 1, 3, 5, 5, 5, 4),
            "Pop" to intArrayOf(-1, 2, 4, 5, 4, 1, -1, -2, -2, -1),
            "Jazz" to intArrayOf(3, 2, 1, 2, -1, -2, 1, 3, 4, 4),
            "Classical" to intArrayOf(4, 3, 2, 1, -1, -1, 1, 3, 4, 4),
            "Bass Boost" to intArrayOf(8, 7, 5, 2, 0, 0, 0, 0, 0, 0),
            "Vocal" to intArrayOf(-2, -1, 1, 4, 5, 4, 2, 0, -1, -2),
            "Electronic" to intArrayOf(6, 4, 1, 0, -1, 2, 4, 5, 5, 4),
        )

        private val reverbNames: List<String> = listOf(
            "None",
            "Small Room",
            "Medium Room",
            "Large Room",
            "Medium Hall",
            "Large Hall",
            "Plate",
        )

        val eqPresets: List<Pair<String, IntArray>>
            get() = eqPresetDefinitions.map { it.first to it.second.copyOf() }

        val reverbPresets: List<String>
            get() = reverbNames.toList()

        fun eqPresetBandsDb(name: String): IntArray =
            eqPresetDefinition(name)?.second?.copyOf() ?: IntArray(EQ_BAND_COUNT)

        fun canonicalEqPresetName(name: String): String =
            eqPresetDefinition(name)?.first ?: name.trim()

        private fun eqPresetDefinition(name: String): Pair<String, IntArray>? {
            val key = name.trim()
            return eqPresetDefinitions.firstOrNull { it.first.equals(key, ignoreCase = true) }
        }

        fun reverbPresetId(name: String): Int {
            val key = name.trim().lowercase().filter { it.isLetterOrDigit() }
            val index = reverbNames.indexOfFirst {
                it.lowercase().filter { ch -> ch.isLetterOrDigit() } == key
            }
            return if (index >= 0) index else REVERB_NONE
        }

        fun reverbPresetName(id: Int): String =
            reverbNames.getOrElse(id) { reverbNames[REVERB_NONE] }

        fun computeLoudnessGainMb(
            preampDb: Float,
            loudnessGainMb: Int,
            normalization: Boolean,
            normalizationGainMb: Int = NORMALIZATION_GAIN_MB,
        ): Int {
            val preamp = if (preampDb.isFinite()) {
                preampDb.coerceIn(MIN_PREAMP_DB, MAX_PREAMP_DB)
            } else {
                0f
            }
            val loudness = loudnessGainMb.coerceIn(MIN_LOUDNESS_GAIN_MB, MAX_LOUDNESS_GAIN_MB)
            val total = preamp * 100f + loudness + if (normalization) normalizationGainMb else 0
            return total.roundToInt().coerceIn(-3000, 15000)
        }

        fun readPreferences(prefs: SharedPreferences, effects: AudioEffects) {
            val preset = prefs.getString(PREF_EQ_PRESET, "Flat") ?: "Flat"
            val bands = parseBandsDb(prefs.getString(PREF_EQ_BANDS, null))
            if (bands != null) {
                effects.restoreEqBands(IntArray(EQ_BAND_COUNT) { bands[it] * 100 }, preset)
            } else {
                effects.applyEqPreset(preset)
                if (effects.eqPreset != preset && preset == "Custom") {
                    effects.restoreEqBands(IntArray(EQ_BAND_COUNT), preset)
                }
            }
            effects.setBassBoost(prefs.getInt(PREF_BASS_BOOST, 0))
            effects.setPreampDb(prefs.getFloat(PREF_PREAMP_DB, 0f))
            effects.setLoudnessGain(prefs.getInt(PREF_LOUDNESS_GAIN_MB, 0))
            effects.setNormalization(prefs.getBoolean(PREF_NORMALIZE, false))
            effects.setReverbPreset(prefs.getString(PREF_REVERB_PRESET, "None") ?: "None")
            effects.setCompressorEnabled(prefs.getBoolean(PREF_COMPRESSOR_ENABLED, false))
            effects.setCompressorThresholdDb(
                prefs.getFloat(PREF_COMPRESSOR_THRESHOLD_DB, DEFAULT_COMPRESSOR_THRESHOLD_DB),
            )
            effects.setCompressorRatio(
                prefs.getFloat(PREF_COMPRESSOR_RATIO, DEFAULT_COMPRESSOR_RATIO),
            )
            effects.setBalance(prefs.getFloat(PREF_BALANCE, 0f))
            effects.setVirtualizerStrength(prefs.getInt(PREF_VIRTUALIZER_STRENGTH, 0))
            effects.setCrossfadeSecs(prefs.getInt(PREF_CROSSFADE_SEC, 0))
        }

        fun writePreferences(prefs: SharedPreferences, effects: AudioEffects) {
            val bandArray = JSONArray()
            effects.eqBandsMb.forEach { levelMb ->
                bandArray.put((levelMb / 100.0).roundToInt().coerceIn(-12, 12))
            }
            prefs.edit()
                .putString(PREF_EQ_BANDS, bandArray.toString())
                .putString(PREF_EQ_PRESET, effects.eqPreset)
                .putInt(PREF_BASS_BOOST, effects.bassBoostStrength)
                .putBoolean(PREF_NORMALIZE, effects.normalization)
                .putInt(PREF_CROSSFADE_SEC, effects.crossfadeSecs)
                .putFloat(PREF_PREAMP_DB, effects.preampDb)
                .putInt(PREF_LOUDNESS_GAIN_MB, effects.loudnessGainMb)
                .putString(PREF_REVERB_PRESET, effects.reverbPreset)
                .putBoolean(PREF_COMPRESSOR_ENABLED, effects.compressorEnabled)
                .putFloat(PREF_COMPRESSOR_THRESHOLD_DB, effects.compressorThresholdDb)
                .putFloat(PREF_COMPRESSOR_RATIO, effects.compressorRatio)
                .putFloat(PREF_BALANCE, effects.balance)
                .putInt(PREF_VIRTUALIZER_STRENGTH, effects.virtualizerStrength)
                .apply()
        }

        private fun parseBandsDb(raw: String?): IntArray? {
            if (raw.isNullOrBlank()) return null
            return try {
                val array = JSONArray(raw)
                IntArray(EQ_BAND_COUNT) { index ->
                    array.optInt(index, 0).coerceIn(-12, 12)
                }
            } catch (_: Exception) {
                null
            }
        }
    }
}
