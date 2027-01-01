package com.soundgiraffe.app.data

import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.tanh

private const val DEFAULT_TRACK_COLOR_VALUE = "#4f8ef7"

data class TrackClip(
    val path: String = "",
    val offsetMs: Long = 0L,
    val startMs: Long = 0L,
    val endMs: Long? = null,
    val gainDb: Float = 0f,
    val fadeInMs: Long = 0L,
    val fadeOutMs: Long = 0L,
)

data class TrackLane(
    val id: String,
    val name: String,
    val color: String = DEFAULT_TRACK_COLOR_VALUE,
    val muted: Boolean = false,
    val solo: Boolean = false,
    val gainDb: Float = 0f,
    val pan: Float = 0f,
    val clips: List<TrackClip> = emptyList(),
)

/** Pure Kotlin version 1 multitrack session model and offline stereo mixer. */
data class MultitrackSession(
    val format: String = FORMAT,
    val version: Int = VERSION,
    val name: String = "",
    val sampleRate: Int = DEFAULT_SAMPLE_RATE,
    val tracks: List<TrackLane> = emptyList(),
    val masterGainDb: Float = 0f,
    val loopStartMs: Long = 0L,
    val loopEndMs: Long = 0L,
    val tempoBpm: Float = DEFAULT_TEMPO_BPM,
    val timeSignature: List<Int> = listOf(4, 4),
) {
    fun validate() {
        require(sampleRate > 0) { "session sample_rate must be greater than zero" }
        require(tempoBpm.isFinite() && tempoBpm > 0f) {
            "session tempo_bpm must be a positive finite number"
        }
        require(timeSignature.size == 2 && timeSignature[0] > 0 && timeSignature[1] > 0) {
            "session time_signature must have positive numerator and denominator"
        }
        require(loopStartMs >= 0L && loopEndMs >= 0L) {
            "session loop bounds must not be negative"
        }
        require(masterGainDb.isFinite()) { "session master_gain_db must be finite" }
        for (track in tracks) {
            require(track.gainDb.isFinite() && track.pan.isFinite()) {
                "track '${track.name}': gain_db and pan must be finite"
            }
            for (clip in track.clips) {
                require(clip.gainDb.isFinite()) {
                    "track '${track.name}' clip '${clip.path}': gain_db must be finite"
                }
                require(clip.offsetMs >= 0L && clip.startMs >= 0L && (clip.endMs ?: 0L) >= 0L) {
                    "track '${track.name}' clip '${clip.path}': times must not be negative"
                }
                require(clip.fadeInMs >= 0L && clip.fadeOutMs >= 0L) {
                    "track '${track.name}' clip '${clip.path}': fade times must not be negative"
                }
            }
        }
    }

    /** Tracks that contribute to the mix. Mute always wins over solo. */
    fun activeTracks(): List<TrackLane> {
        val anySolo = tracks.any { it.solo }
        return tracks.filter { track ->
            if (anySolo) track.solo && !track.muted else !track.muted
        }
    }

    fun durationMs(clipSamples: Map<String, DecodedAudio> = emptyMap()): Long {
        var end = 0L
        for (track in tracks) {
            for (clip in track.clips) {
                val explicit = clip.endMs?.let { (it - clip.startMs).coerceAtLeast(0L) }
                val decoded = lookupClip(clipSamples, clip.path)
                val duration = explicit ?: decoded?.let {
                    (it.durationMs - clip.startMs).coerceAtLeast(0L)
                } ?: 0L
                val clipEnd = if (clip.offsetMs > Long.MAX_VALUE - duration) {
                    Long.MAX_VALUE
                } else {
                    clip.offsetMs + duration
                }
                if (clipEnd > end) end = clipEnd
            }
        }
        return end
    }

    fun toJson(): String = MultitrackSession.toJson(this)

    fun save(file: File): File = MultitrackSession.save(this, file)

    fun save(path: String): File = MultitrackSession.save(this, File(path))

    fun mixdown(clipSamples: Map<String, DecodedAudio>): FloatArray =
        MultitrackSession.mixdown(this, clipSamples)

    fun exportWav(
        clipSamples: Map<String, DecodedAudio>,
        file: File,
        bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
    ): File = MultitrackSession.exportWav(this, clipSamples, file, bitDepth)

    fun exportWav(
        clipSamples: Map<String, DecodedAudio>,
        path: String,
        bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
    ): File = MultitrackSession.exportWav(this, clipSamples, File(path), bitDepth)

    fun moveClip(laneIndex: Int, clipIndex: Int, newOffsetMs: Long): MultitrackSession =
        com.soundgiraffe.app.data.moveClip(this, laneIndex, clipIndex, newOffsetMs)

    fun trimClip(
        laneIndex: Int,
        clipIndex: Int,
        startMs: Long,
        endMs: Long?,
    ): MultitrackSession = com.soundgiraffe.app.data.trimClip(this, laneIndex, clipIndex, startMs, endMs)

    fun splitClip(
        laneIndex: Int,
        clipIndex: Int,
        atMs: Long,
        clipDurationsMs: Map<String, Long> = emptyMap(),
    ): MultitrackSession =
        com.soundgiraffe.app.data.splitClip(this, laneIndex, clipIndex, atMs, clipDurationsMs)

    fun setClipGain(laneIndex: Int, clipIndex: Int, gainDb: Float): MultitrackSession =
        com.soundgiraffe.app.data.setClipGain(this, laneIndex, clipIndex, gainDb)

    fun setClipFade(
        laneIndex: Int,
        clipIndex: Int,
        fadeInMs: Long,
        fadeOutMs: Long,
    ): MultitrackSession =
        com.soundgiraffe.app.data.setClipFade(this, laneIndex, clipIndex, fadeInMs, fadeOutMs)

    companion object {
        const val FORMAT = "soundgiraffe-multitrack"
        const val VERSION = 1
        const val EXTENSION = ".sgsession"
        const val DEFAULT_SAMPLE_RATE = 44_100
        const val DEFAULT_TEMPO_BPM = 120f
        const val DEFAULT_TRACK_COLOR = DEFAULT_TRACK_COLOR_VALUE
        const val MAX_SESSION_BYTES = 4L * 1024L * 1024L
        const val MAX_NAME_LEN = 128
        const val MAX_MIXDOWN_MS = 10L * 60L * 1000L
        const val MAX_MIXDOWN_BYTES = 64L * 1024L * 1024L
        const val LIMITER_THRESHOLD = 0.85f
        const val LIMITER_CEILING = 1.0f
        private const val MIX_CHANNELS = 2
        private const val SAMPLE_BYTES = 4

        fun new(name: String): MultitrackSession = MultitrackSession(name = name)

        fun toJson(session: MultitrackSession): String {
            val root = JSONObject()
                .put("format", session.format)
                .put("version", session.version)
                .put("name", session.name)
                .put("sample_rate", session.sampleRate)
                .put("tempo_bpm", session.tempoBpm.toDouble())
                .put("time_signature", JSONArray(session.timeSignature))
                .put("loop_start_ms", session.loopStartMs)
                .put("loop_end_ms", session.loopEndMs)
                .put("master_gain_db", session.masterGainDb.toDouble())
            val tracksArray = JSONArray()
            for (track in session.tracks) {
                val trackObj = JSONObject()
                    .put("id", track.id)
                    .put("name", track.name)
                    .put("color", track.color)
                    .put("muted", track.muted)
                    .put("solo", track.solo)
                    .put("gain_db", track.gainDb.toDouble())
                    .put("pan", track.pan.toDouble())
                val clipsArray = JSONArray()
                for (clip in track.clips) {
                    val clipObj = JSONObject()
                        .put("path", clip.path)
                        .put("offset_ms", clip.offsetMs)
                        .put("start_ms", clip.startMs)
                        .put("gain_db", clip.gainDb.toDouble())
                        .put("fade_in_ms", clip.fadeInMs)
                        .put("fade_out_ms", clip.fadeOutMs)
                    if (clip.endMs != null) {
                        clipObj.put("end_ms", clip.endMs)
                    } else {
                        clipObj.put("end_ms", JSONObject.NULL)
                    }
                    clipsArray.put(clipObj)
                }
                trackObj.put("clips", clipsArray)
                tracksArray.put(trackObj)
            }
            root.put("tracks", tracksArray)
            return root.toString(2)
        }

        fun fromJson(text: String): MultitrackSession {
            require(text.toByteArray(Charsets.UTF_8).size <= MAX_SESSION_BYTES) {
                "session exceeds $MAX_SESSION_BYTES byte limit"
            }
            val root = try {
                JSONObject(text)
            } catch (e: Exception) {
                throw IllegalArgumentException("invalid session JSON: ${e.message}", e)
            }
            val format = root.optString("format", "")
            require(format == FORMAT) { "unexpected session format '$format'" }
            val version = root.optInt("version", -1)
            require(version == VERSION) { "unsupported session version $version" }

            val sampleRate = root.optInt("sample_rate", DEFAULT_SAMPLE_RATE)
            val tempo = optFloat(root, listOf("tempo_bpm"), DEFAULT_TEMPO_BPM)
            val timeSignature = parseTimeSignature(root.optJSONArray("time_signature"))
            val loopStart = optLong(root, listOf("loop_start_ms", "loop_start"), 0L)
            val loopEnd = optLong(root, listOf("loop_end_ms", "loop_end"), 0L)
            val masterGain = when {
                root.has("master_gain_db") && !root.isNull("master_gain_db") ->
                    root.optDouble("master_gain_db", 0.0).toFloat()
                root.has("master_gain") && !root.isNull("master_gain") ->
                    root.optDouble("master_gain", 0.0).toFloat()
                root.optJSONObject("master_fx") != null ->
                    root.optJSONObject("master_fx")?.optDouble("channel_gain_db", 0.0)?.toFloat() ?: 0f
                else -> 0f
            }

            val tracksArray = root.optJSONArray("tracks") ?: root.optJSONArray("lanes") ?: JSONArray()
            val tracks = (0 until tracksArray.length()).map { index ->
                val trackObj = tracksArray.optJSONObject(index)
                    ?: throw IllegalArgumentException("invalid session track at index $index")
                val clipsArray = trackObj.optJSONArray("clips") ?: JSONArray()
                val clips = (0 until clipsArray.length()).map { clipIndex ->
                    val clipObj = clipsArray.optJSONObject(clipIndex)
                        ?: throw IllegalArgumentException("invalid clip at track $index index $clipIndex")
                    val endMs = when {
                        clipObj.has("end_ms") && !clipObj.isNull("end_ms") ->
                            clipObj.optLong("end_ms", 0L)
                        clipObj.has("end") && !clipObj.isNull("end") ->
                            clipObj.optLong("end", 0L)
                        else -> null
                    }
                    TrackClip(
                        path = clipObj.optString("path", ""),
                        offsetMs = optLong(clipObj, listOf("offset_ms", "offset"), 0L),
                        startMs = optLong(clipObj, listOf("start_ms", "start"), 0L),
                        endMs = endMs,
                        gainDb = optFloat(clipObj, listOf("gain_db", "gain"), 0f),
                        fadeInMs = optLong(clipObj, listOf("fade_in_ms", "fade_in"), 0L),
                        fadeOutMs = optLong(clipObj, listOf("fade_out_ms", "fade_out"), 0L),
                    )
                }
                TrackLane(
                    id = trackObj.optString("id", ""),
                    name = trackObj.optString("name", ""),
                    color = trackObj.optString("color", DEFAULT_TRACK_COLOR)
                        .ifBlank { DEFAULT_TRACK_COLOR },
                    muted = trackObj.optBoolean("muted", false),
                    solo = trackObj.optBoolean("solo", false),
                    gainDb = optFloat(trackObj, listOf("gain_db", "gain"), 0f),
                    pan = trackObj.optDouble("pan", 0.0).toFloat(),
                    clips = clips,
                )
            }
            val session = MultitrackSession(
                format = format,
                version = version,
                name = root.optString("name", ""),
                sampleRate = sampleRate,
                tracks = tracks,
                masterGainDb = masterGain,
                loopStartMs = loopStart,
                loopEndMs = loopEnd,
                tempoBpm = tempo,
                timeSignature = timeSignature,
            )
            session.validate()
            return session
        }

        fun load(file: File): MultitrackSession {
            require(file.isFile) { "${file.path}: session file not found" }
            require(file.length() <= MAX_SESSION_BYTES) {
                "${file.path}: session exceeds $MAX_SESSION_BYTES byte limit"
            }
            val text = try {
                file.readText(Charsets.UTF_8)
            } catch (e: Exception) {
                throw IllegalArgumentException("${file.path}: ${e.message}", e)
            }
            return try {
                fromJson(text)
            } catch (e: IllegalArgumentException) {
                throw IllegalArgumentException("${file.path}: ${e.message}", e)
            }
        }

        fun load(path: String): MultitrackSession = load(File(path))

        fun save(session: MultitrackSession, file: File): File {
            session.validate()
            val json = session.toJson()
            val bytes = json.toByteArray(Charsets.UTF_8)
            require(bytes.size <= MAX_SESSION_BYTES) {
                "session exceeds $MAX_SESSION_BYTES byte limit"
            }
            val parent = file.absoluteFile.parentFile
            if (parent != null && !parent.exists()) parent.mkdirs()
            val temp = File(parent, ".${file.name}.tmp-${System.nanoTime()}")
            try {
                temp.writeBytes(bytes)
                try {
                    Files.move(
                        temp.toPath(),
                        file.toPath(),
                        StandardCopyOption.REPLACE_EXISTING,
                        StandardCopyOption.ATOMIC_MOVE,
                    )
                } catch (_: Exception) {
                    Files.move(
                        temp.toPath(),
                        file.toPath(),
                        StandardCopyOption.REPLACE_EXISTING,
                    )
                }
            } finally {
                if (temp.exists()) temp.delete()
            }
            return file
        }

        fun save(session: MultitrackSession, path: String): File = save(session, File(path))

        fun mixdown(
            session: MultitrackSession,
            clipSamples: Map<String, DecodedAudio>,
        ): FloatArray {
            session.validate()
            val sessionRate = session.sampleRate
            val maxFramesByDuration = (MAX_MIXDOWN_MS * sessionRate.toLong()) / 1000L
            val maxFramesByBuffer = MAX_MIXDOWN_BYTES / (MIX_CHANNELS * SAMPLE_BYTES)

            var totalFrames = 0L
            for (track in session.tracks) {
                for (clip in track.clips) {
                    val explicit = clip.endMs?.let { (it - clip.startMs).coerceAtLeast(0L) } ?: 0L
                    val destStart = msToFrames(clip.offsetMs, sessionRate)
                    val lengthFrames = msToFrames(explicit, sessionRate)
                    val end = saturatingAdd(destStart, lengthFrames)
                    if (end > totalFrames) totalFrames = end
                }
            }
            if (totalFrames > maxFramesByDuration) {
                val durationMs = (totalFrames * 1000L) / sessionRate
                throw IllegalArgumentException(
                    "arrangement duration $durationMs ms exceeds $MAX_MIXDOWN_MS ms mixdown limit",
                )
            }
            var bufferBytes = totalFrames * MIX_CHANNELS * SAMPLE_BYTES
            if (totalFrames > maxFramesByBuffer || bufferBytes > MAX_MIXDOWN_BYTES) {
                throw IllegalArgumentException(
                    "mix buffer $bufferBytes bytes exceeds $MAX_MIXDOWN_BYTES byte limit",
                )
            }

            val prepared = mutableListOf<PreparedClip>()
            val activeTracks = session.activeTracks()
            val activeSet = activeTracks.toSet()
            totalFrames = 0L

            for (track in session.tracks) {
                val trackActive = track in activeSet
                val trackGain = dbToGain(track.gainDb)
                val (panL, panR) = panGains(track.pan)
                for (clip in track.clips) {
                    if (!trackActive) {
                        val explicit = clip.endMs?.let { (it - clip.startMs).coerceAtLeast(0L) } ?: 0L
                        val destStart = msToFrames(clip.offsetMs, sessionRate)
                        val lengthFrames = msToFrames(explicit, sessionRate)
                        val end = saturatingAdd(destStart, lengthFrames)
                        if (end > totalFrames) totalFrames = end
                        continue
                    }
                    val decoded = lookupClip(clipSamples, clip.path)
                        ?: throw IllegalArgumentException(
                            "track '${track.name}' clip '${clip.path}': missing decoded audio",
                        )
                    require(decoded.channels > 0 && decoded.sampleRate > 0) {
                        "track '${track.name}' clip '${clip.path}': invalid decoded audio"
                    }
                    require(decoded.samples.size % decoded.channels == 0) {
                        "track '${track.name}' clip '${clip.path}': misaligned decoded audio"
                    }
                    val decodedFrames = decoded.frames
                    val srcStart = msToFrames(clip.startMs, decoded.sampleRate)
                        .coerceAtMost(decodedFrames.toLong()).toInt()
                    val srcEnd = (clip.endMs?.let { msToFrames(it, decoded.sampleRate) }
                        ?: decodedFrames.toLong())
                        .coerceAtMost(decodedFrames.toLong()).toInt()
                    if (srcEnd <= srcStart) continue
                    val srcFrames = srcEnd - srcStart
                    val outFrames = if (decoded.sampleRate == sessionRate) {
                        srcFrames.toLong()
                    } else {
                        ceil(
                            srcFrames.toDouble() * sessionRate.toDouble() /
                                decoded.sampleRate.toDouble(),
                        ).toLong()
                    }
                    if (outFrames <= 0L) continue
                    val destStart = msToFrames(clip.offsetMs, sessionRate)
                    val destEnd = saturatingAdd(destStart, outFrames)
                    if (destEnd > totalFrames) totalFrames = destEnd
                    prepared.add(
                        PreparedClip(
                            decoded = decoded,
                            srcStart = srcStart,
                            srcEnd = srcEnd,
                            destStart = destStart,
                            outFrames = outFrames,
                            gain = trackGain * dbToGain(clip.gainDb),
                            panL = panL,
                            panR = panR,
                            fadeInFrames = msToFrames(clip.fadeInMs, sessionRate),
                            fadeOutFrames = msToFrames(clip.fadeOutMs, sessionRate),
                        ),
                    )
                }
            }

            if (totalFrames > maxFramesByDuration) {
                val durationMs = (totalFrames * 1000L) / sessionRate
                throw IllegalArgumentException(
                    "arrangement duration $durationMs ms exceeds $MAX_MIXDOWN_MS ms mixdown limit",
                )
            }
            bufferBytes = totalFrames * MIX_CHANNELS * SAMPLE_BYTES
            if (totalFrames > maxFramesByBuffer || bufferBytes > MAX_MIXDOWN_BYTES) {
                throw IllegalArgumentException(
                    "mix buffer $bufferBytes bytes exceeds $MAX_MIXDOWN_BYTES byte limit",
                )
            }
            val frameCount = totalFrames.toInt()
            val mix = FloatArray(frameCount * MIX_CHANNELS)

            for (clip in prepared) {
                val decoded = clip.decoded
                val channels = decoded.channels
                val samples = decoded.samples
                val destStart = clip.destStart.toInt()
                val ratio = decoded.sampleRate.toDouble() / sessionRate.toDouble()
                val gainL = clip.gain * clip.panL
                val gainR = clip.gain * clip.panR
                val outFrames = clip.outFrames.toInt()
                val fadeInFrames = clip.fadeInFrames.coerceAtMost(clip.outFrames).toInt()
                val fadeOutFrames = clip.fadeOutFrames.coerceAtMost(clip.outFrames).toInt()
                for (frame in 0 until outFrames) {
                    val (left, right) = if (decoded.sampleRate == sessionRate) {
                        val sourceFrame = clip.srcStart + frame
                        samplePair(samples, sourceFrame * channels, channels)
                    } else {
                        val position = clip.srcStart.toDouble() + frame.toDouble() * ratio
                        val index = kotlin.math.floor(position).toInt()
                        if (index >= clip.srcEnd) break
                        val next = (index + 1).coerceAtMost(clip.srcEnd - 1)
                        val fraction = (position - index).toFloat()
                        val (l0, r0) = samplePair(samples, index * channels, channels)
                        val (l1, r1) = samplePair(samples, next * channels, channels)
                        (l0 + (l1 - l0) * fraction) to (r0 + (r1 - r0) * fraction)
                    }
                    var envelope = 1f
                    if (fadeInFrames > 0 && frame < fadeInFrames) {
                        envelope *= frame.toFloat() / fadeInFrames.toFloat()
                    }
                    if (fadeOutFrames > 0 && frame >= outFrames - fadeOutFrames) {
                        val offset = frame - (outFrames - fadeOutFrames)
                        envelope *= (fadeOutFrames - 1 - offset).toFloat() / fadeOutFrames.toFloat()
                    }
                    val destinationFrame = destStart + frame
                    if (destinationFrame >= frameCount) break
                    val outIndex = destinationFrame * MIX_CHANNELS
                    mix[outIndex] += left * gainL * envelope
                    mix[outIndex + 1] += right * gainR * envelope
                }
            }

            val master = dbToGain(session.masterGainDb)
            for (index in mix.indices) {
                mix[index] = softLimit(mix[index] * master)
            }
            return mix
        }

        fun exportWav(
            session: MultitrackSession,
            clipSamples: Map<String, DecodedAudio>,
            file: File,
            bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
        ): File {
            val mix = mixdown(session, clipSamples)
            return OfflineAudioEditor.renderToWavFile(mix, MIX_CHANNELS, session.sampleRate, file, bitDepth)
        }

        fun exportWav(
            session: MultitrackSession,
            clipSamples: Map<String, DecodedAudio>,
            path: String,
            bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
        ): File = exportWav(session, clipSamples, File(path), bitDepth)

        private data class PreparedClip(
            val decoded: DecodedAudio,
            val srcStart: Int,
            val srcEnd: Int,
            val destStart: Long,
            val outFrames: Long,
            val gain: Float,
            val panL: Float,
            val panR: Float,
            val fadeInFrames: Long,
            val fadeOutFrames: Long,
        )

        private fun lookupClip(
            clipSamples: Map<String, DecodedAudio>,
            path: String,
        ): DecodedAudio? {
            clipSamples[path]?.let { return it }
            if (path.isNotBlank()) {
                val name = File(path).name
                if (name != path) return clipSamples[name]
            }
            return null
        }

        private fun parseTimeSignature(array: JSONArray?): List<Int> {
            if (array == null || array.length() < 2) return listOf(4, 4)
            return listOf(array.optInt(0, 4), array.optInt(1, 4))
        }

        private fun optFloat(obj: JSONObject, keys: List<String>, default: Float): Float {
            for (key in keys) {
                if (obj.has(key) && !obj.isNull(key)) {
                    val value = obj.optDouble(key, default.toDouble())
                    return if (value.isFinite()) value.toFloat() else Float.NaN
                }
            }
            return default
        }

        private fun optLong(obj: JSONObject, keys: List<String>, default: Long): Long {
            for (key in keys) {
                if (obj.has(key) && !obj.isNull(key)) return obj.optLong(key, default)
            }
            return default
        }

        private fun msToFrames(ms: Long, sampleRate: Int): Long {
            if (ms <= 0L) return 0L
            val rate = sampleRate.toLong()
            if (ms > Long.MAX_VALUE / rate) return Long.MAX_VALUE
            return (ms * rate) / 1000L
        }

        private fun saturatingAdd(a: Long, b: Long): Long =
            if (a > Long.MAX_VALUE - b) Long.MAX_VALUE else a + b

        private fun dbToGain(db: Float): Float {
            val clamped = db.coerceIn(-120f, 24f)
            return 10.0.pow(clamped.toDouble() / 20.0).toFloat()
        }

        private fun panGains(pan: Float): Pair<Float, Float> {
            val clamped = pan.coerceIn(-1f, 1f)
            if (clamped == 0f) return 1f to 1f
            val angle = (clamped + 1f).toDouble() * PI / 4.0
            val sqrt2 = kotlin.math.sqrt(2.0)
            return (cos(angle) * sqrt2).toFloat() to (sin(angle) * sqrt2).toFloat()
        }

        private fun samplePair(samples: FloatArray, base: Int, channels: Int): Pair<Float, Float> {
            val left = samples[base]
            val right = if (channels >= 2) samples[base + 1] else left
            return left to right
        }

        private fun softLimit(sample: Float): Float {
            if (!sample.isFinite()) return 0f
            val magnitude = abs(sample)
            if (magnitude <= LIMITER_THRESHOLD) return sample
            val headroom = LIMITER_CEILING - LIMITER_THRESHOLD
            val limited = LIMITER_THRESHOLD +
                headroom * tanh(((magnitude - LIMITER_THRESHOLD) / headroom).toDouble()).toFloat()
            return if (sample < 0f) -limited else limited
        }
    }
}

fun mixdown(
    session: MultitrackSession,
    clipSamples: Map<String, DecodedAudio>,
): FloatArray = MultitrackSession.mixdown(session, clipSamples)

fun exportWav(
    session: MultitrackSession,
    clipSamples: Map<String, DecodedAudio>,
    file: File,
    bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
): File = MultitrackSession.exportWav(session, clipSamples, file, bitDepth)

fun exportWav(
    session: MultitrackSession,
    clipSamples: Map<String, DecodedAudio>,
    path: String,
    bitDepth: Int = OfflineAudioEditor.BIT_DEPTH_PCM24,
): File = MultitrackSession.exportWav(session, clipSamples, path, bitDepth)

private fun findLane(session: MultitrackSession, laneIndex: Int): TrackLane =
    session.tracks.getOrNull(laneIndex)
        ?: throw IllegalArgumentException(
            "track index $laneIndex out of range (${session.tracks.size} tracks)",
        )

private fun updateClip(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    transform: (TrackClip) -> TrackClip,
): MultitrackSession {
    val lane = findLane(session, laneIndex)
    val clip = lane.clips.getOrNull(clipIndex)
        ?: throw IllegalArgumentException(
            "track $laneIndex: clip index $clipIndex out of range (${lane.clips.size} clips)",
        )
    val updatedClips = lane.clips.toMutableList()
    updatedClips[clipIndex] = transform(clip)
    val updatedTracks = session.tracks.toMutableList()
    updatedTracks[laneIndex] = lane.copy(clips = updatedClips)
    return session.copy(tracks = updatedTracks)
}

/** Moves a clip to a new timeline position without mutating the input session. */
fun moveClip(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    newOffsetMs: Long,
): MultitrackSession {
    require(newOffsetMs >= 0L) { "clip offset_ms must not be negative" }
    return updateClip(session, laneIndex, clipIndex) { clip ->
        clip.copy(offsetMs = newOffsetMs)
    }
}

/** Sets a clip's source trim range without mutating the input session. */
fun trimClip(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    startMs: Long,
    endMs: Long?,
): MultitrackSession {
    require(startMs >= 0L) { "clip start_ms must not be negative" }
    if (endMs != null) {
        require(endMs > startMs) {
            "trim end_ms $endMs must be greater than start_ms $startMs"
        }
    }
    return updateClip(session, laneIndex, clipIndex) { clip ->
        clip.copy(startMs = startMs, endMs = endMs)
    }
}

/** Sets a clip's gain in dB without mutating the input session. */
fun setClipGain(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    gainDb: Float,
): MultitrackSession {
    require(gainDb.isFinite()) { "clip gain_db must be finite" }
    return updateClip(session, laneIndex, clipIndex) { clip ->
        clip.copy(gainDb = gainDb)
    }
}

/** Sets a clip's fade envelopes in milliseconds without mutating the input session. */
fun setClipFade(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    fadeInMs: Long,
    fadeOutMs: Long,
): MultitrackSession {
    require(fadeInMs >= 0L) { "clip fade_in_ms must not be negative" }
    require(fadeOutMs >= 0L) { "clip fade_out_ms must not be negative" }
    return updateClip(session, laneIndex, clipIndex) { clip ->
        clip.copy(fadeInMs = fadeInMs, fadeOutMs = fadeOutMs)
    }
}

private fun lookupClipDuration(
    durations: Map<String, Long>,
    path: String,
): Long? {
    durations[path]?.let { return it }
    if (path.isNotBlank()) {
        val name = File(path).name
        if (name != path) return durations[name]
    }
    return null
}

private fun clipLengthForSplit(clip: TrackClip, durations: Map<String, Long>): Long {
    val endMs = clip.endMs
    if (endMs != null) {
        require(endMs > clip.startMs) {
            "clip '${clip.path}': end_ms $endMs must be greater than start_ms ${clip.startMs}"
        }
        return endMs - clip.startMs
    }
    val totalMs = lookupClipDuration(durations, clip.path)
        ?: throw IllegalArgumentException(
            "clip '${clip.path}': cannot determine media duration to split clip",
        )
    require(totalMs > clip.startMs) {
        "clip '${clip.path}': start_ms ${clip.startMs} is beyond media duration $totalMs ms"
    }
    return totalMs - clip.startMs
}

/**
 * Splits a clip at timeline time [atMs], inserting the right-hand part directly
 * after the original clip. Fades follow the split: the left part keeps the
 * fade-in and the right part keeps the fade-out.
 */
fun splitClip(
    session: MultitrackSession,
    laneIndex: Int,
    clipIndex: Int,
    atMs: Long,
    clipDurationsMs: Map<String, Long> = emptyMap(),
): MultitrackSession {
    val lane = findLane(session, laneIndex)
    val original = lane.clips.getOrNull(clipIndex)
        ?: throw IllegalArgumentException(
            "track $laneIndex: clip index $clipIndex out of range (${lane.clips.size} clips)",
        )
    if (atMs <= original.offsetMs) {
        throw IllegalArgumentException(
            "split point $atMs ms is at or before clip start ${original.offsetMs} ms",
        )
    }
    val lengthMs = clipLengthForSplit(original, clipDurationsMs)
    val relative = atMs - original.offsetMs
    if (relative >= lengthMs) {
        val endMs = if (original.offsetMs > Long.MAX_VALUE - lengthMs) {
            Long.MAX_VALUE
        } else {
            original.offsetMs + lengthMs
        }
        throw IllegalArgumentException(
            "split point $atMs ms is at or after clip end $endMs ms",
        )
    }
    if (original.offsetMs > Long.MAX_VALUE - relative) {
        throw IllegalArgumentException("clip offset overflow while splitting")
    }
    if (original.startMs > Long.MAX_VALUE - relative) {
        throw IllegalArgumentException("clip source position overflow while splitting")
    }
    val leftEnd = original.startMs + relative
    val left = original.copy(endMs = leftEnd, fadeOutMs = 0L)
    val right = original.copy(
        offsetMs = original.offsetMs + relative,
        startMs = leftEnd,
        fadeInMs = 0L,
    )
    val updatedClips = lane.clips.toMutableList()
    updatedClips[clipIndex] = left
    updatedClips.add(clipIndex + 1, right)
    val updatedTracks = session.tracks.toMutableList()
    updatedTracks[laneIndex] = lane.copy(clips = updatedClips)
    return session.copy(tracks = updatedTracks)
}

/**
 * Undo/redo history storing session snapshots as JSON. The undo and redo
 * stacks are each capped at [MAX_ENTRIES] snapshots.
 */
class TimelineHistory(
    initial: MultitrackSession,
    private val maxEntries: Int = MAX_ENTRIES,
) {
    companion object {
        const val MAX_ENTRIES = 50
        const val MAX_SNAPSHOTS = MAX_ENTRIES
        const val CAPACITY = MAX_ENTRIES
    }

    var current: MultitrackSession = initial
        private set

    private val undoStack = ArrayDeque<String>()
    private val redoStack = ArrayDeque<String>()

    init {
        require(maxEntries > 0) { "history capacity must be greater than zero" }
    }

    val canUndo: Boolean get() = undoStack.isNotEmpty()
    val canRedo: Boolean get() = redoStack.isNotEmpty()
    val undoDepth: Int get() = undoStack.size
    val redoDepth: Int get() = redoStack.size

    fun snapshot(): String = MultitrackSession.toJson(current)

    fun snapshot(session: MultitrackSession): String = MultitrackSession.toJson(session)

    fun record(next: MultitrackSession): MultitrackSession {
        val nextSnapshot = MultitrackSession.toJson(next)
        if (nextSnapshot == MultitrackSession.toJson(current)) return current
        pushBounded(undoStack, MultitrackSession.toJson(current))
        redoStack.clear()
        current = next
        return current
    }

    fun push(next: MultitrackSession): MultitrackSession = record(next)

    fun commit(next: MultitrackSession): MultitrackSession = record(next)

    fun apply(transform: (MultitrackSession) -> MultitrackSession): MultitrackSession =
        record(transform(current))

    fun undo(): MultitrackSession? {
        if (undoStack.isEmpty()) return null
        val snapshot = undoStack.removeLast()
        pushBounded(redoStack, MultitrackSession.toJson(current))
        current = MultitrackSession.fromJson(snapshot)
        return current
    }

    fun redo(): MultitrackSession? {
        if (redoStack.isEmpty()) return null
        val snapshot = redoStack.removeLast()
        pushBounded(undoStack, MultitrackSession.toJson(current))
        current = MultitrackSession.fromJson(snapshot)
        return current
    }

    fun reset(session: MultitrackSession) {
        undoStack.clear()
        redoStack.clear()
        current = session
    }

    private fun pushBounded(stack: ArrayDeque<String>, snapshot: String) {
        stack.addLast(snapshot)
        while (stack.size > maxEntries) stack.removeFirst()
    }
}
