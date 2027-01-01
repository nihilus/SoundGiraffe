package com.soundgiraffe.app.data

import android.media.audiofx.Visualizer
import kotlin.math.ceil
import kotlin.math.pow

/** In-process audio spectrum and waveform capture for the active playback session. */
object AudioVisualizer {
    const val BAND_COUNT = 24
    const val WAVEFORM_SAMPLES_MAX = 1024

    private const val CAPTURE_SIZE = 1024
    private const val MIN_BAND_FREQ_HZ = 40.0
    private const val MAX_BAND_FREQ_HZ = 16_000.0
    private const val MIN_FFT_DB = -80f
    private const val MAX_FFT_DB = 0f
    private const val ATTACK_FACTOR = 0.55f
    private const val DECAY_FACTOR = 0.12f

    @Volatile
    var active: Boolean = false

    private val lock = Any()
    private var visualizer: Visualizer? = null
    private var sessionId: Int = 0
    private var generation: Int = 0
    private var lastSamplingRate: Int = 0
    private var statusMessage: String = "idle"
    private val smoothedBands = FloatArray(BAND_COUNT)
    private val latestWaveform = FloatArray(WAVEFORM_SAMPLES_MAX)
    private var waveformLength: Int = 0

    /** Latest 24 log-spaced normalized spectrum bands (0..1). */
    fun bands(): FloatArray = synchronized(lock) {
        if (!active) FloatArray(BAND_COUNT) else smoothedBands.copyOf()
    }

    /** Latest waveform resampled to [samples] points normalized to -1..1. */
    fun waveform(samples: Int = 128): FloatArray {
        if (samples <= 0) return FloatArray(0)
        val count = samples.coerceAtMost(WAVEFORM_SAMPLES_MAX)
        val source = synchronized(lock) {
            if (!active || waveformLength <= 0) FloatArray(0)
            else latestWaveform.copyOf(waveformLength)
        }
        if (source.isEmpty()) return FloatArray(count)
        val out = FloatArray(count)
        if (count == 1) {
            out[0] = source[source.size / 2].coerceIn(-1f, 1f)
            return out
        }
        val lastIndex = source.size - 1
        for (i in 0 until count) {
            val position = i.toFloat() * lastIndex / (count - 1).toFloat()
            val low = position.toInt().coerceIn(0, lastIndex)
            val high = (low + 1).coerceAtMost(lastIndex)
            val fraction = position - low
            val sample = source[low] * (1f - fraction) + source[high] * fraction
            out[i] = sample.coerceIn(-1f, 1f)
        }
        return out
    }

    /** Human-readable diagnostics without session secrets. */
    fun status(): String = synchronized(lock) {
        val session = if (sessionId == 0) "none" else sessionId.toString()
        "active=$active session=$session state=$statusMessage rate=$lastSamplingRate"
    }

    fun attach(audioSessionId: Int) {
        if (audioSessionId <= 0) {
            detachInternal("no_session")
            return
        }
        val previous: Visualizer?
        val token: Int
        synchronized(lock) {
            if (active && visualizer != null && sessionId == audioSessionId) return
            previous = visualizer
            visualizer = null
            active = false
            sessionId = 0
            lastSamplingRate = 0
            token = ++generation
            statusMessage = "attaching"
            clearBuffersLocked()
        }
        releaseQuietly(previous)

        var created: Visualizer? = null
        var failure: String? = null
        try {
            val v = Visualizer(audioSessionId)
            created = v
            val captureResult = v.setCaptureSize(CAPTURE_SIZE)
            if (captureResult != Visualizer.SUCCESS) {
                failure = "capture_size_error_$captureResult"
            } else {
                val listenerResult = v.setDataCaptureListener(
                    captureListener,
                    Visualizer.getMaxCaptureRate(),
                    true,
                    true,
                )
                if (listenerResult != Visualizer.SUCCESS) {
                    failure = "listener_error_$listenerResult"
                } else {
                    val enabledResult = v.setEnabled(true)
                    if (enabledResult != Visualizer.SUCCESS) {
                        failure = "enable_error_$enabledResult"
                    }
                }
            }
        } catch (_: SecurityException) {
            failure = "permission_denied"
        } catch (_: UnsupportedOperationException) {
            failure = "unsupported"
        } catch (_: RuntimeException) {
            failure = "unavailable"
        } catch (_: LinkageError) {
            failure = "unsupported"
        }

        if (failure != null) {
            releaseQuietly(created)
            synchronized(lock) {
                if (generation == token) {
                    visualizer = null
                    sessionId = 0
                    active = false
                    statusMessage = failure!!
                }
            }
            return
        }

        val installed = created!!
        val superseded = synchronized(lock) {
            if (generation != token) {
                true
            } else {
                visualizer = installed
                sessionId = audioSessionId
                active = true
                statusMessage = "running"
                false
            }
        }
        if (superseded) releaseQuietly(installed)
    }

    fun detach() {
        detachInternal("detached")
    }

    private fun detachInternal(message: String) {
        val previous: Visualizer?
        synchronized(lock) {
            generation++
            previous = visualizer
            visualizer = null
            sessionId = 0
            active = false
            lastSamplingRate = 0
            statusMessage = message
            clearBuffersLocked()
        }
        releaseQuietly(previous)
    }

    private fun clearBuffersLocked() {
        smoothedBands.fill(0f)
        latestWaveform.fill(0f)
        waveformLength = 0
    }

    private fun releaseQuietly(target: Visualizer?) {
        if (target == null) return
        try {
            target.setEnabled(false)
        } catch (_: Exception) {
        }
        try {
            target.release()
        } catch (_: Exception) {
        }
    }

    private val captureListener = object : Visualizer.OnDataCaptureListener {
        override fun onWaveFormDataCapture(
            visualizer: Visualizer?,
            waveform: ByteArray?,
            samplingRate: Int,
        ) {
            if (visualizer == null || waveform == null) return
            handleWaveform(visualizer, waveform, samplingRate)
        }

        override fun onFftDataCapture(
            visualizer: Visualizer?,
            fft: ByteArray?,
            samplingRate: Int,
        ) {
            if (visualizer == null || fft == null) return
            handleFft(visualizer, fft, samplingRate)
        }
    }

    private fun handleWaveform(source: Visualizer, data: ByteArray, samplingRate: Int) {
        if (data.isEmpty()) return
        synchronized(lock) {
            if (visualizer !== source || !active) return
            val length = data.size.coerceAtMost(latestWaveform.size)
            for (i in 0 until length) {
                val sample = ((data[i].toInt() and 0xFF) - 128) / 128f
                latestWaveform[i] = sample.coerceIn(-1f, 1f)
            }
            waveformLength = length
            if (samplingRate > 0) lastSamplingRate = samplingRate
        }
    }

    private fun handleFft(source: Visualizer, data: ByteArray, samplingRate: Int) {
        if (data.isEmpty()) return
        val rate = if (samplingRate > 0) samplingRate.toFloat() else 44_100f
        val target = computeBands(data, rate)
        synchronized(lock) {
            if (visualizer !== source || !active) return
            if (samplingRate > 0) lastSamplingRate = samplingRate
            for (band in 0 until BAND_COUNT) {
                val current = smoothedBands[band]
                val goal = target[band]
                val factor = if (goal > current) ATTACK_FACTOR else DECAY_FACTOR
                smoothedBands[band] = (current + (goal - current) * factor).coerceIn(0f, 1f)
            }
        }
    }

    private fun computeBands(fft: ByteArray, samplingRate: Float): FloatArray {
        val result = FloatArray(BAND_COUNT)
        val binWidth = samplingRate / CAPTURE_SIZE
        if (binWidth <= 0f) return result
        val nyquist = samplingRate / 2f
        val fMin = MIN_BAND_FREQ_HZ.toFloat().coerceAtLeast(binWidth)
        val fMax = MAX_BAND_FREQ_HZ.toFloat().coerceAtMost(nyquist).coerceAtLeast(fMin * 2f)
        val ratio = (fMax / fMin).toDouble()
        val lastBin = fft.size - 1
        var previousEnd = 1.coerceAtMost(lastBin)

        for (band in 0 until BAND_COUNT) {
            val highFreq = fMin * ratio.pow((band + 1).toDouble() / BAND_COUNT)
            val startBin = previousEnd
            val endBin = ceil(highFreq / binWidth).toInt()
                .coerceIn(startBin + 1, fft.size)
            var sum = 0f
            for (bin in startBin until endBin) {
                val db = fft[bin].toFloat().coerceIn(MIN_FFT_DB, MAX_FFT_DB)
                sum += (db - MIN_FFT_DB) / (MAX_FFT_DB - MIN_FFT_DB)
            }
            result[band] = (sum / (endBin - startBin).coerceAtLeast(1)).coerceIn(0f, 1f)
            previousEnd = endBin
            if (previousEnd >= fft.size) {
                // Remaining higher bands inherit silence when bins are exhausted.
                for (rest in band + 1 until BAND_COUNT) result[rest] = 0f
                break
            }
        }
        return result
    }
}
