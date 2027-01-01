package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.content.SharedPreferences
import android.os.Bundle
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.VolumeDown
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.AudioEffects
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.playback.PlaybackService
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.sendCustomCommand
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sin

private const val PREFS_NAME = AudioEffects.PREFS_NAME
private const val PREF_EQ_BANDS = AudioEffects.PREF_EQ_BANDS
private const val PREF_EQ_PRESET = AudioEffects.PREF_EQ_PRESET
private const val PREF_BASS_BOOST = AudioEffects.PREF_BASS_BOOST
private const val PREF_NORMALIZE = AudioEffects.PREF_NORMALIZE
private const val PREF_CROSSFADE_SEC = AudioEffects.PREF_CROSSFADE_SEC
private const val PREF_MASTER_VOLUME = AudioEffects.PREF_MASTER_VOLUME
private const val PREF_PREAMP_DB = AudioEffects.PREF_PREAMP_DB
private const val PREF_REVERB_PRESET = AudioEffects.PREF_REVERB_PRESET
private const val PREF_COMPRESSOR_ENABLED = AudioEffects.PREF_COMPRESSOR_ENABLED
private const val PREF_COMPRESSOR_THRESHOLD_DB = AudioEffects.PREF_COMPRESSOR_THRESHOLD_DB
private const val PREF_COMPRESSOR_RATIO = AudioEffects.PREF_COMPRESSOR_RATIO
private const val PREF_BALANCE = AudioEffects.PREF_BALANCE
private const val PREF_STRIPS = "mixer_strips_json"

private const val BAND_MIN_DB = -12
private const val BAND_MAX_DB = 12
private const val MAX_GAIN = 1.5f
private const val METER_SEGMENTS = 16
private const val FALLBACK_CHANNELS = 8
private const val PREAMP_MIN_DB = -12f
private const val PREAMP_MAX_DB = 12f
private const val COMPRESSOR_MIN_THRESHOLD_DB = -60f
private const val COMPRESSOR_MAX_THRESHOLD_DB = 0f
private const val COMPRESSOR_MIN_RATIO = 1f
private const val COMPRESSOR_MAX_RATIO = 20f

private val BAND_LABELS = listOf("60", "170", "310", "600", "1k", "3k", "6k", "12k", "14k", "16k")
private val REVERB_OPTIONS = listOf(
    "None",
    "Small Room",
    "Medium Room",
    "Large Room",
    "Medium Hall",
    "Large Hall",
    "Plate",
)
private val SLEEP_TIMER_OPTIONS = listOf(5, 15, 30, 60)

private val PRESETS: List<Pair<String, IntArray>> = listOf(
    "Flat" to intArrayOf(0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
    "Rock" to intArrayOf(5, 3, -1, -2, 1, 3, 5, 5, 5, 4),
    "Pop" to intArrayOf(-1, 2, 4, 5, 4, 1, -1, -2, -2, -1),
    "Jazz" to intArrayOf(3, 2, 1, 2, -1, -2, 1, 3, 4, 4),
    "Classical" to intArrayOf(4, 3, 2, 1, -1, -1, 1, 3, 4, 4),
    "Bass Boost" to intArrayOf(8, 7, 5, 2, 0, 0, 0, 0, 0, 0),
    "Vocal" to intArrayOf(-2, -1, 1, 4, 5, 4, 2, 0, -1, -2),
    "Electronic" to intArrayOf(6, 4, 1, 0, -1, 2, 4, 5, 5, 4),
)

private val CHANNEL_TINTS = listOf(
    Color(0xFF5BEB5B),
    Color(0xFF6EC2FF),
    Color(0xFFFFD54F),
    Color(0xFFFF8A65),
    Color(0xFFBA68C8),
    Color(0xFF4DD0E1),
)

private data class ChannelSettings(
    val gain: Float = 1f,
    val pan: Float = 0f,
    val muted: Boolean = false,
    val solo: Boolean = false,
)

private data class MixerChannel(
    val id: String,
    val title: String,
    val subtitle: String,
    val number: Int,
    val isCurrent: Boolean,
)

@Composable
fun MixerConsoleScreen(
    controller: MediaController?,
    state: PlayerSnapshot,
    repository: LibraryRepository,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    val prefs = remember(context) { context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE) }

    var bands by remember { mutableStateOf(loadBands(prefs)) }
    var activePreset by remember { mutableStateOf(prefs.getString(PREF_EQ_PRESET, "Flat") ?: "Flat") }
    var bassBoost by remember { mutableStateOf(prefs.getInt(PREF_BASS_BOOST, 0)) }
    var normalize by remember { mutableStateOf(prefs.getBoolean(PREF_NORMALIZE, false)) }
    var crossfadeSec by remember { mutableStateOf(prefs.getInt(PREF_CROSSFADE_SEC, 0)) }
    var preampDb by remember {
        mutableStateOf(prefs.getFloat(PREF_PREAMP_DB, 0f).coerceIn(PREAMP_MIN_DB, PREAMP_MAX_DB))
    }
    var reverbPreset by remember { mutableStateOf(prefs.getString(PREF_REVERB_PRESET, "None") ?: "None") }
    var compressorEnabled by remember { mutableStateOf(prefs.getBoolean(PREF_COMPRESSOR_ENABLED, false)) }
    var compressorThreshold by remember {
        mutableStateOf(
            prefs.getFloat(PREF_COMPRESSOR_THRESHOLD_DB, -18f)
                .coerceIn(COMPRESSOR_MIN_THRESHOLD_DB, COMPRESSOR_MAX_THRESHOLD_DB),
        )
    }
    var compressorRatio by remember {
        mutableStateOf(
            prefs.getFloat(PREF_COMPRESSOR_RATIO, 3f).coerceIn(COMPRESSOR_MIN_RATIO, COMPRESSOR_MAX_RATIO),
        )
    }
    var balance by remember { mutableStateOf(prefs.getFloat(PREF_BALANCE, 0f).coerceIn(-1f, 1f)) }
    var sleepMinutes by remember { mutableStateOf(0) }
    var strips by remember { mutableStateOf(loadStrips(prefs)) }
    var fallbackTracks by remember { mutableStateOf(emptyList<Track>()) }

    LaunchedEffect(Unit) {
        fallbackTracks = withContext(Dispatchers.IO) { repository.loadLocalTracks().take(FALLBACK_CHANNELS) }
    }

    LaunchedEffect(controller) {
        val ctrl = controller ?: return@LaunchedEffect
        if (activePreset == "Custom") {
            bands.forEachIndexed { index, db ->
                sendBand(ctrl, index, db)
            }
        } else {
            sendCustomCommand(
                ctrl,
                PlaybackService.EQ_PRESET_COMMAND,
                Bundle().apply { putString("preset", activePreset) },
            )
        }
        sendCustomCommand(
            ctrl,
            PlaybackService.BASS_BOOST_COMMAND,
            Bundle().apply { putInt("strength", bassBoost) },
        )
        sendCustomCommand(
            ctrl,
            PlaybackService.NORMALIZE_CMD,
            Bundle().apply { putBoolean("enabled", normalize) },
        )
        sendCustomCommand(
            ctrl,
            PlaybackService.CROSSFADE_CMD,
            Bundle().apply { putInt("seconds", crossfadeSec) },
        )
        sendPreamp(ctrl, preampDb)
        sendCustomCommand(
            ctrl,
            PlaybackService.REVERB_CMD,
            Bundle().apply { putString("preset", reverbPreset) },
        )
        sendCompressor(ctrl, compressorEnabled, compressorThreshold, compressorRatio)
        sendCustomCommand(
            ctrl,
            PlaybackService.BALANCE_CMD,
            Bundle().apply { putFloat("balance", balance) },
        )
    }

    val channels = rememberMixerChannels(controller, state, fallbackTracks)
    val anySolo = channels.any { strips[it.id]?.solo == true }

    fun updateStrip(id: String, transform: (ChannelSettings) -> ChannelSettings) {
        val updated = strips.toMutableMap()
        updated[id] = transform(updated[id] ?: ChannelSettings())
        strips = updated
        saveStrips(prefs, updated)
    }

    fun setBand(index: Int, db: Int) {
        val updated = bands.copyOf()
        updated[index] = db
        bands = updated
        activePreset = "Custom"
        saveBands(prefs, updated)
        prefs.edit().putString(PREF_EQ_PRESET, "Custom").apply()
        controller?.let { sendBand(it, index, db) }
    }

    fun applyPreset(name: String, values: IntArray) {
        bands = values.copyOf()
        activePreset = name
        saveBands(prefs, bands)
        prefs.edit().putString(PREF_EQ_PRESET, name).apply()
        sendCustomCommand(
            controller,
            PlaybackService.EQ_PRESET_COMMAND,
            Bundle().apply { putString("preset", name) },
        )
    }

    fun setBassBoost(strength: Int) {
        bassBoost = strength
        prefs.edit().putInt(PREF_BASS_BOOST, strength).apply()
        sendCustomCommand(
            controller,
            PlaybackService.BASS_BOOST_COMMAND,
            Bundle().apply { putInt("strength", strength) },
        )
    }

    fun setNormalize(enabled: Boolean) {
        normalize = enabled
        prefs.edit().putBoolean(PREF_NORMALIZE, enabled).apply()
        sendCustomCommand(
            controller,
            PlaybackService.NORMALIZE_CMD,
            Bundle().apply { putBoolean("enabled", enabled) },
        )
    }

    fun setCrossfade(seconds: Int) {
        crossfadeSec = seconds
        prefs.edit().putInt(PREF_CROSSFADE_SEC, seconds).apply()
        sendCustomCommand(
            controller,
            PlaybackService.CROSSFADE_CMD,
            Bundle().apply { putInt("seconds", seconds) },
        )
    }

    fun setPreamp(db: Float) {
        val clamped = db.coerceIn(PREAMP_MIN_DB, PREAMP_MAX_DB)
        preampDb = clamped
        prefs.edit().putFloat(PREF_PREAMP_DB, clamped).apply()
        sendPreamp(controller, clamped)
    }

    fun setReverb(preset: String) {
        reverbPreset = preset
        prefs.edit().putString(PREF_REVERB_PRESET, preset).apply()
        sendCustomCommand(
            controller,
            PlaybackService.REVERB_CMD,
            Bundle().apply { putString("preset", preset) },
        )
    }

    fun setCompressorEnabled(enabled: Boolean) {
        compressorEnabled = enabled
        prefs.edit().putBoolean(PREF_COMPRESSOR_ENABLED, enabled).apply()
        sendCompressor(controller, enabled, compressorThreshold, compressorRatio)
    }

    fun setCompressorThreshold(db: Float) {
        val clamped = db.coerceIn(COMPRESSOR_MIN_THRESHOLD_DB, COMPRESSOR_MAX_THRESHOLD_DB)
        compressorThreshold = clamped
        prefs.edit().putFloat(PREF_COMPRESSOR_THRESHOLD_DB, clamped).apply()
        sendCompressor(controller, compressorEnabled, clamped, compressorRatio)
    }

    fun setCompressorRatio(ratio: Float) {
        val clamped = ratio.coerceIn(COMPRESSOR_MIN_RATIO, COMPRESSOR_MAX_RATIO)
        compressorRatio = clamped
        prefs.edit().putFloat(PREF_COMPRESSOR_RATIO, clamped).apply()
        sendCompressor(controller, compressorEnabled, compressorThreshold, clamped)
    }

    fun setBalance(value: Float) {
        val clamped = value.coerceIn(-1f, 1f)
        balance = clamped
        prefs.edit().putFloat(PREF_BALANCE, clamped).apply()
        sendCustomCommand(
            controller,
            PlaybackService.BALANCE_CMD,
            Bundle().apply { putFloat("balance", clamped) },
        )
    }

    fun setSleepTimer(minutes: Int) {
        sleepMinutes = minutes
        sendCustomCommand(
            controller,
            PlaybackService.SLEEP_TIMER_CMD,
            Bundle().apply { putInt("minutes", minutes) },
        )
    }

    fun setMasterVolume(volume: Float) {
        controller?.setVolume(volume)
        prefs.edit().putFloat(PREF_MASTER_VOLUME, volume).apply()
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = "MIXER CONSOLE",
            style = MaterialTheme.typography.titleMedium,
            color = colors.text,
            letterSpacing = 2.sp,
        )
        LcdPanel(
            title = state.title.ifBlank { "Mixer" },
            subtitle = listOf(state.artist, "CH ${channels.firstOrNull { it.isCurrent }?.number ?: 0}/${channels.size}")
                .filter { it.isNotBlank() }.joinToString("  "),
            status = buildString {
                append(if (state.isPlaying) "PLAY" else "PAUSED")
                append("  EQ: ${activePreset.uppercase()}")
                if (preampDb != 0f) append("  PRE ${formatSignedDb(preampDb)}dB")
                if (normalize) append("  NORM")
                if (crossfadeSec > 0) append("  XFADE ${crossfadeSec}s")
                if (reverbPreset != "None") append("  REV ${reverbPreset.uppercase()}")
                if (compressorEnabled) append("  COMP")
                if (balance != 0f) append("  BAL ${formatPan(balance)}")
                if (sleepMinutes > 0) append("  SLEEP ${sleepMinutes}m")
                if (anySolo) append("  SOLO")
            },
            marquee = state.title.length > 24,
        )

        Surface(
            color = colors.panel,
            border = BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = "MASTER STRIP",
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.text,
                    letterSpacing = 1.sp,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = if (state.volume <= 0f) Icons.Filled.VolumeDown else Icons.Filled.VolumeUp,
                        contentDescription = "Master volume",
                        tint = colors.text,
                    )
                    Slider(
                        value = state.volume,
                        valueRange = 0f..1f,
                        onValueChange = ::setMasterVolume,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = "${(state.volume * 100).roundToInt()}%",
                        color = colors.lcd_fg,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        textAlign = TextAlign.End,
                        modifier = Modifier.width(44.dp),
                    )
                }

                Text(
                    text = "10-BAND MASTER EQ",
                    style = MaterialTheme.typography.labelMedium,
                    color = colors.text.copy(alpha = 0.8f),
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    bands.forEachIndexed { index, db ->
                        MiniEqBar(
                            label = BAND_LABELS[index],
                            db = db,
                            onDbChange = { setBand(index, it) },
                            modifier = Modifier.width(42.dp),
                        )
                    }
                }

                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    PRESETS.forEach { (name, values) ->
                        WinampBevelButton(
                            label = name,
                            active = activePreset == name,
                            onClick = { applyPreset(name, values) },
                        )
                    }
                }

                Column {
                    Text(
                        text = "BASS BOOST  ${bassBoost / 10}%",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = bassBoost.toFloat(),
                        valueRange = 0f..1000f,
                        steps = 9,
                        onValueChange = { setBassBoost(it.roundToInt()) },
                    )
                }

                Column {
                    Text(
                        text = "PREAMP  ${formatSignedDb(preampDb)} dB",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = preampDb,
                        valueRange = PREAMP_MIN_DB..PREAMP_MAX_DB,
                        steps = 47,
                        onValueChange = { setPreamp((it * 2).roundToInt() / 2f) },
                    )
                }

                Column {
                    Text(
                        text = "BALANCE  ${formatPan(balance)}",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = balance,
                        valueRange = -1f..1f,
                        steps = 19,
                        onValueChange = { setBalance((it * 10).roundToInt() / 10f) },
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = "Normalize",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                        modifier = Modifier.weight(1f),
                    )
                    Switch(checked = normalize, onCheckedChange = ::setNormalize)
                }

                Column {
                    Text(
                        text = "Crossfade  ${if (crossfadeSec == 0) "Off" else "$crossfadeSec s"}",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = crossfadeSec.toFloat(),
                        valueRange = 0f..12f,
                        steps = 11,
                        onValueChange = { setCrossfade(it.roundToInt()) },
                    )
                }

                Text(
                    text = "REVERB  ${reverbPreset.uppercase()}",
                    style = MaterialTheme.typography.labelMedium,
                    color = colors.text,
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    REVERB_OPTIONS.forEach { preset ->
                        WinampBevelButton(
                            label = preset,
                            active = reverbPreset == preset,
                            onClick = { setReverb(preset) },
                        )
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = "Compressor",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                        modifier = Modifier.weight(1f),
                    )
                    Switch(checked = compressorEnabled, onCheckedChange = ::setCompressorEnabled)
                }
                Column {
                    Text(
                        text = "THRESHOLD  ${formatSignedDb(compressorThreshold)} dB",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = compressorThreshold,
                        valueRange = COMPRESSOR_MIN_THRESHOLD_DB..COMPRESSOR_MAX_THRESHOLD_DB,
                        steps = 59,
                        onValueChange = { setCompressorThreshold(it.roundToInt().toFloat()) },
                    )
                }
                Column {
                    Text(
                        text = "RATIO  ${formatRatio(compressorRatio)}:1",
                        style = MaterialTheme.typography.labelMedium,
                        color = colors.text,
                    )
                    Slider(
                        value = compressorRatio,
                        valueRange = COMPRESSOR_MIN_RATIO..COMPRESSOR_MAX_RATIO,
                        steps = 37,
                        onValueChange = { setCompressorRatio((it * 2).roundToInt() / 2f) },
                    )
                }

                Text(
                    text = "SLEEP TIMER  ${if (sleepMinutes == 0) "Off" else "$sleepMinutes min"}",
                    style = MaterialTheme.typography.labelMedium,
                    color = colors.text,
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    SLEEP_TIMER_OPTIONS.forEach { minutes ->
                        WinampBevelButton(
                            label = "${minutes}m",
                            active = sleepMinutes == minutes,
                            onClick = {
                                setSleepTimer(if (sleepMinutes == minutes) 0 else minutes)
                            },
                        )
                    }
                    WinampBevelButton(
                        label = "Off",
                        active = sleepMinutes == 0,
                        onClick = { setSleepTimer(0) },
                    )
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = "CHANNEL STRIPS  (${channels.size})",
                style = MaterialTheme.typography.titleSmall,
                color = colors.text,
                letterSpacing = 1.sp,
            )
            Text(
                text = if (anySolo) "SOLO ACTIVE" else "ALL TO MASTER",
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
            )
        }

        if (channels.isEmpty()) {
            Text(
                text = "No tracks in the queue. Add music in Library to populate channel strips.",
                style = MaterialTheme.typography.bodySmall,
                color = colors.text.copy(alpha = 0.75f),
            )
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                channels.forEach { channel ->
                    val settings = strips[channel.id] ?: ChannelSettings()
                    val routed = !settings.muted && (!anySolo || settings.solo)
                    ChannelStrip(
                        channel = channel,
                        settings = settings,
                        routed = routed,
                        playing = state.isPlaying,
                        phaseOffset = state.positionMs,
                        onGainChange = { gain -> updateStrip(channel.id) { it.copy(gain = gain) } },
                        onPanChange = { pan -> updateStrip(channel.id) { it.copy(pan = pan) } },
                        onToggleMute = { updateStrip(channel.id) { it.copy(muted = !it.muted) } },
                        onToggleSolo = { updateStrip(channel.id) { it.copy(solo = !it.solo) } },
                    )
                }
            }
        }
    }
}

@Composable
private fun rememberMixerChannels(
    controller: MediaController?,
    state: PlayerSnapshot,
    fallbackTracks: List<Track>,
): List<MixerChannel> = remember(controller, state.mediaId, state.isPlaying, fallbackTracks) {
    val ctrl = controller
    val count = ctrl?.mediaItemCount ?: 0
    if (ctrl != null && count > 0) {
        val currentIndex = ctrl.currentMediaItemIndex
        (0 until count).mapNotNull { index ->
            val item = runCatching { ctrl.getMediaItemAt(index) }.getOrNull() ?: return@mapNotNull null
            MixerChannel(
                id = item.mediaId.ifBlank { "queue-$index" },
                title = item.mediaMetadata.title?.toString().orEmpty().ifBlank { "Channel ${index + 1}" },
                subtitle = item.mediaMetadata.artist?.toString().orEmpty(),
                number = index + 1,
                isCurrent = index == currentIndex,
            )
        }
    } else {
        fallbackTracks.mapIndexed { index, track ->
            MixerChannel(
                id = track.id,
                title = track.title.ifBlank { "Channel ${index + 1}" },
                subtitle = track.artist,
                number = index + 1,
                isCurrent = track.id == state.mediaId,
            )
        }
    }
}

private fun sendBand(controller: MediaController, index: Int, db: Int) {
    sendCustomCommand(
        controller,
        PlaybackService.EQ_BAND_COMMAND,
        Bundle().apply {
            putInt("band", index)
            putInt("level_mb", db * 100)
        },
    )
}

private fun sendPreamp(controller: MediaController?, preampDb: Float) {
    sendCustomCommand(
        controller,
        PlaybackService.PREAMP_CMD,
        Bundle().apply { putFloat("preamp_db", preampDb) },
    )
}

private fun sendCompressor(
    controller: MediaController?,
    enabled: Boolean,
    thresholdDb: Float,
    ratio: Float,
) {
    sendCustomCommand(
        controller,
        PlaybackService.COMPRESSOR_CMD,
        Bundle().apply {
            putBoolean("enabled", enabled)
            putFloat("threshold_db", thresholdDb)
            putFloat("ratio", ratio)
        },
    )
}

private fun formatSignedDb(value: Float): String {
    val text = String.format(Locale.US, "%.1f", value)
    return if (value > 0f) "+$text" else text
}

private fun formatRatio(value: Float): String =
    String.format(Locale.US, "%.1f", value)

private fun loadBands(prefs: SharedPreferences): IntArray {
    val text = prefs.getString(PREF_EQ_BANDS, null) ?: return IntArray(10)
    return try {
        val arr = JSONArray(text)
        IntArray(10) { index -> arr.optInt(index, 0).coerceIn(BAND_MIN_DB, BAND_MAX_DB) }
    } catch (_: Exception) {
        IntArray(10)
    }
}

private fun saveBands(prefs: SharedPreferences, bands: IntArray) {
    val arr = JSONArray()
    bands.forEach { arr.put(it) }
    prefs.edit().putString(PREF_EQ_BANDS, arr.toString()).apply()
}

private fun loadStrips(prefs: SharedPreferences): Map<String, ChannelSettings> {
    val text = prefs.getString(PREF_STRIPS, null) ?: return emptyMap()
    return try {
        val root = JSONObject(text)
        val keys = root.keys()
        val out = mutableMapOf<String, ChannelSettings>()
        while (keys.hasNext()) {
            val id = keys.next()
            val o = root.optJSONObject(id) ?: continue
            out[id] = ChannelSettings(
                gain = o.optDouble("gain", 1.0).toFloat().coerceIn(0f, MAX_GAIN),
                pan = o.optDouble("pan", 0.0).toFloat().coerceIn(-1f, 1f),
                muted = o.optBoolean("muted", false),
                solo = o.optBoolean("solo", false),
            )
        }
        out
    } catch (_: Exception) {
        emptyMap()
    }
}

private fun saveStrips(prefs: SharedPreferences, strips: Map<String, ChannelSettings>) {
    val root = JSONObject()
    strips.forEach { (id, s) ->
        root.put(
            id,
            JSONObject()
                .put("gain", s.gain.toDouble())
                .put("pan", s.pan.toDouble())
                .put("muted", s.muted)
                .put("solo", s.solo),
        )
    }
    prefs.edit().putString(PREF_STRIPS, root.toString()).apply()
}

@Composable
private fun MiniEqBar(
    label: String,
    db: Int,
    onDbChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Text(
            text = if (db > 0) "+$db" else "$db",
            color = colors.lcd_fg,
            fontFamily = FontFamily.Monospace,
            fontSize = 9.sp,
            maxLines = 1,
        )
        VerticalFader(
            value = db.toFloat(),
            valueRange = BAND_MIN_DB.toFloat()..BAND_MAX_DB.toFloat(),
            onValueChange = { onDbChange(it.roundToInt()) },
            fillColor = colors.lcd_fg,
            bipolar = true,
            modifier = Modifier
                .fillMaxWidth()
                .height(76.dp),
        )
        Text(
            text = label,
            color = colors.text.copy(alpha = 0.8f),
            fontSize = 9.sp,
            maxLines = 1,
        )
    }
}

@Composable
private fun VerticalFader(
    value: Float,
    valueRange: ClosedFloatingPointRange<Float>,
    onValueChange: (Float) -> Unit,
    fillColor: Color,
    modifier: Modifier = Modifier,
    bipolar: Boolean = false,
) {
    val colors = LocalSkinColors.current
    var anchor by remember { mutableStateOf(value) }
    var current by remember { mutableStateOf(value) }
    current = value
    val span = (valueRange.endInclusive - valueRange.start).coerceAtLeast(0.001f)

    Canvas(
        modifier = modifier
            .background(colors.lcd_bg, RoundedCornerShape(2.dp))
            .border(1.dp, colors.bevel_dark, RoundedCornerShape(2.dp))
            .pointerInput(Unit) {
                detectVerticalDragGestures(
                    onDragStart = { anchor = current },
                    onVerticalDrag = { change, dragAmount ->
                        change.consume()
                        val delta = -dragAmount / size.height.coerceAtLeast(1) * span
                        onValueChange((anchor + delta).coerceIn(valueRange))
                    },
                )
            },
    ) {
        val pad = 2.dp.toPx()
        val usable = size.height - pad * 2
        val barWidth = size.width * 0.56f
        val left = (size.width - barWidth) / 2f
        drawLine(
            color = colors.bevel_light.copy(alpha = 0.35f),
            start = Offset(0f, size.height / 2f),
            end = Offset(size.width, size.height / 2f),
            strokeWidth = 1.dp.toPx(),
        )
        val capY: Float
        if (bipolar) {
            val mid = size.height / 2f
            val half = usable / 2f
            val level = (value / valueRange.endInclusive) * half
            capY = mid - level
            if (level >= 0f) {
                drawRect(fillColor, Offset(left, capY), Size(barWidth, level))
            } else {
                drawRect(colors.accent, Offset(left, mid), Size(barWidth, -level))
            }
        } else {
            val frac = ((value - valueRange.start) / span).coerceIn(0f, 1f)
            val level = frac * usable
            capY = size.height - pad - level
            drawRect(fillColor, Offset(left, capY), Size(barWidth, level))
        }
        drawRect(
            color = colors.bevel_light,
            topLeft = Offset(0f, (capY - 1.dp.toPx()).coerceIn(0f, size.height - 2.dp.toPx())),
            size = Size(size.width, 2.dp.toPx()),
        )
    }
}

@Composable
private fun ChannelStrip(
    channel: MixerChannel,
    settings: ChannelSettings,
    routed: Boolean,
    playing: Boolean,
    phaseOffset: Long,
    onGainChange: (Float) -> Unit,
    onPanChange: (Float) -> Unit,
    onToggleMute: () -> Unit,
    onToggleSolo: () -> Unit,
) {
    val colors = LocalSkinColors.current
    val tint = if (channel.isCurrent) colors.accent else CHANNEL_TINTS[(channel.number - 1) % CHANNEL_TINTS.size]
    val transition = rememberInfiniteTransition(label = "channelMeter")
    val phase by transition.animateFloat(
        initialValue = 0f,
        targetValue = (2 * Math.PI).toFloat(),
        animationSpec = infiniteRepeatable(
            animation = tween(
                durationMillis = 950 + (channel.number % 4) * 170,
                easing = LinearEasing,
            ),
            repeatMode = RepeatMode.Restart,
        ),
        label = "meterPhase",
    )
    val meterLevel = remember(phase, playing, settings.gain, routed, channel.isCurrent, phaseOffset) {
        if (!playing || !routed) {
            0.03f
        } else {
            val wave = 0.5f + 0.5f * sin(phase + channel.number * 0.9f + phaseOffset * 0.001f)
            val envelope = if (channel.isCurrent) 0.28f + 0.72f * wave else 0.06f + 0.16f * wave
            (envelope * (settings.gain / MAX_GAIN) * 1.35f).coerceIn(0.04f, 1f)
        }
    }

    Surface(
        color = colors.panel,
        border = BorderStroke(1.dp, if (channel.isCurrent) colors.accent else colors.bevel_dark),
        shape = RoundedCornerShape(3.dp),
        modifier = Modifier.width(132.dp),
    ) {
        Column(
            modifier = Modifier.padding(8.dp),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(4.dp)
                    .background(tint, RoundedCornerShape(2.dp)),
            )
            Text(
                text = "CH ${"%02d".format(channel.number)}${if (channel.isCurrent) "  ●" else ""}",
                color = colors.text,
                fontSize = 10.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
            )
            Text(
                text = channel.title,
                color = colors.text,
                fontSize = 11.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = channel.subtitle,
                color = colors.text.copy(alpha = 0.65f),
                fontSize = 9.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                VerticalFader(
                    value = settings.gain,
                    valueRange = 0f..MAX_GAIN,
                    onValueChange = onGainChange,
                    fillColor = colors.lcd_fg,
                    modifier = Modifier
                        .weight(1f)
                        .height(112.dp),
                )
                MeterBar(
                    level = meterLevel,
                    modifier = Modifier
                        .width(14.dp)
                        .height(112.dp),
                )
            }

            Text(
                text = "GAIN ${(settings.gain * 100).roundToInt()}%",
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 9.sp,
                maxLines = 1,
            )
            Text(
                text = "PAN ${formatPan(settings.pan)}",
                color = colors.text,
                fontFamily = FontFamily.Monospace,
                fontSize = 9.sp,
                maxLines = 1,
            )
            Slider(
                value = settings.pan,
                valueRange = -1f..1f,
                steps = 8,
                onValueChange = onPanChange,
                modifier = Modifier.height(28.dp),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                WinampBevelButton(
                    label = "M",
                    active = settings.muted,
                    onClick = onToggleMute,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "S",
                    active = settings.solo,
                    onClick = onToggleSolo,
                    modifier = Modifier.weight(1f),
                )
            }

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(7.dp)
                        .background(
                            if (routed) colors.lcd_fg else colors.bevel_dark,
                            RoundedCornerShape(4.dp),
                        ),
                )
                Text(
                    text = "→ MASTER",
                    color = if (routed) colors.lcd_fg else colors.text.copy(alpha = 0.45f),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 8.sp,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun MeterBar(level: Float, modifier: Modifier = Modifier) {
    val colors = LocalSkinColors.current
    Canvas(
        modifier = modifier
            .background(colors.lcd_bg, RoundedCornerShape(2.dp))
            .border(1.dp, colors.bevel_dark, RoundedCornerShape(2.dp)),
    ) {
        val pad = 2.dp.toPx()
        val gap = 2.dp.toPx()
        val segHeight = (size.height - pad * 2 - gap * (METER_SEGMENTS - 1)) / METER_SEGMENTS
        val lit = (level * METER_SEGMENTS).roundToInt()
        for (segment in 0 until METER_SEGMENTS) {
            val top = size.height - pad - (segment + 1) * segHeight - segment * gap
            val color = when {
                segment >= METER_SEGMENTS - 2 -> Color(0xFFFF5252)
                segment >= METER_SEGMENTS - 6 -> Color(0xFFFFD54F)
                else -> Color(0xFF5BEB5B)
            }
            drawRect(
                color = if (segment < lit) color else color.copy(alpha = 0.12f),
                topLeft = Offset(pad, top),
                size = Size(size.width - pad * 2, segHeight),
            )
        }
    }
}

private fun formatPan(pan: Float): String = when {
    abs(pan) < 0.05f -> "C"
    pan < 0f -> "L${(-pan * 100).roundToInt()}"
    else -> "R${(pan * 100).roundToInt()}"
}
