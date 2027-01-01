package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.content.SharedPreferences
import android.os.Bundle
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.R
import com.soundgiraffe.app.data.AudioEffects
import com.soundgiraffe.app.playback.PlaybackService
import com.soundgiraffe.app.ui.sendCustomCommand
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import org.json.JSONArray
import kotlin.math.roundToInt

private val BAND_LABELS = listOf("60", "170", "310", "600", "1k", "3k", "6k", "12k", "14k", "16k")
private const val BAND_MIN_DB = -12
private const val BAND_MAX_DB = 12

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

@Composable
fun EqualizerScreen(
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    val context = LocalContext.current
    val prefs = remember(context) {
        context.getSharedPreferences(AudioEffects.PREFS_NAME, Context.MODE_PRIVATE)
    }
    var bands by remember { mutableStateOf(loadEqBands(prefs)) }
    var activePreset by remember {
        mutableStateOf(prefs.getString(AudioEffects.PREF_EQ_PRESET, "Flat") ?: "Flat")
    }
    var bassBoost by remember { mutableStateOf(prefs.getInt(AudioEffects.PREF_BASS_BOOST, 0)) }

    LaunchedEffect(controller) {
        val ctrl = controller ?: return@LaunchedEffect
        if (activePreset == "Custom") {
            bands.forEachIndexed { index, db ->
                sendCustomCommand(
                    ctrl,
                    PlaybackService.EQ_BAND_COMMAND,
                    Bundle().apply {
                        putInt("band", index)
                        putInt("level_mb", db * 100)
                    },
                )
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
    }

    fun setBand(index: Int, db: Int) {
        val updated = bands.copyOf()
        updated[index] = db
        bands = updated
        activePreset = "Custom"
        saveEqBands(prefs, updated, "Custom")
        sendCustomCommand(
            controller,
            PlaybackService.EQ_BAND_COMMAND,
            Bundle().apply {
                putInt("band", index)
                putInt("level_mb", db * 100)
            },
        )
    }

    fun applyPreset(name: String, values: IntArray) {
        bands = values.copyOf()
        activePreset = name
        saveEqBands(prefs, bands, name)
        sendCustomCommand(
            controller,
            PlaybackService.EQ_PRESET_COMMAND,
            Bundle().apply { putString("preset", name) },
        )
    }

    fun setBassBoost(strength: Int) {
        bassBoost = strength
        prefs.edit().putInt(AudioEffects.PREF_BASS_BOOST, strength).apply()
        sendCustomCommand(
            controller,
            PlaybackService.BASS_BOOST_COMMAND,
            Bundle().apply { putInt("strength", strength) },
        )
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Text(
            text = "10-BAND EQUALIZER",
            style = MaterialTheme.typography.titleMedium,
            color = colors.text,
            letterSpacing = 2.sp,
        )
        Surface(
            color = colors.lcd_bg,
            border = androidx.compose.foundation.BorderStroke(2.dp, colors.bevel_dark),
            shape = androidx.compose.foundation.shape.RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                text = "PRESET: ${activePreset.uppercase()}",
                color = colors.lcd_fg,
                fontFamily = FontFamily.Monospace,
                fontSize = 16.sp,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
            )
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            for ((name, values) in PRESETS) {
                WinampEqPresetButton(
                    label = name,
                    active = activePreset == name,
                    onClick = { applyPreset(name, values) },
                )
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = androidx.compose.foundation.shape.RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                bands.forEachIndexed { index, db ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = "${BAND_LABELS[index]} Hz",
                            style = MaterialTheme.typography.labelMedium,
                            modifier = Modifier.weight(0.8f),
                        )
                        Slider(
                            value = db.toFloat(),
                            valueRange = BAND_MIN_DB.toFloat()..BAND_MAX_DB.toFloat(),
                            steps = BAND_MAX_DB - BAND_MIN_DB - 1,
                            onValueChange = { setBand(index, it.roundToInt()) },
                            modifier = Modifier.weight(2f),
                        )
                        Text(
                            text = "${if (db > 0) "+" else ""}${db} dB",
                            style = MaterialTheme.typography.labelSmall,
                            textAlign = TextAlign.End,
                            modifier = Modifier.weight(0.8f),
                        )
                    }
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = androidx.compose.foundation.shape.RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text("Bass Boost: ${bassBoost / 10}%", style = MaterialTheme.typography.titleSmall)
                Slider(
                    value = bassBoost.toFloat(),
                    valueRange = 0f..1000f,
                    steps = 9,
                    onValueChange = { setBassBoost(it.roundToInt()) },
                )
            }
        }

        Text(
            text = stringResource(R.string.equalizer_note),
            style = MaterialTheme.typography.bodySmall,
            color = colors.text.copy(alpha = 0.75f),
        )
    }
}

@Composable
private fun WinampEqPresetButton(
    label: String,
    active: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    com.soundgiraffe.app.ui.theme.WinampBevelButton(
        label = label,
        onClick = onClick,
        active = active,
        modifier = modifier,
    )
}

private fun loadEqBands(prefs: SharedPreferences): IntArray {
    val text = prefs.getString(AudioEffects.PREF_EQ_BANDS, null) ?: return IntArray(10)
    return try {
        val array = JSONArray(text)
        IntArray(10) { index ->
            array.optInt(index, 0).coerceIn(BAND_MIN_DB, BAND_MAX_DB)
        }
    } catch (_: Exception) {
        IntArray(10)
    }
}

private fun saveEqBands(prefs: SharedPreferences, bands: IntArray, preset: String) {
    val array = JSONArray()
    bands.forEach { array.put(it) }
    prefs.edit()
        .putString(AudioEffects.PREF_EQ_BANDS, array.toString())
        .putString(AudioEffects.PREF_EQ_PRESET, preset)
        .apply()
}
