package com.soundgiraffe.app.ui.screens

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import com.soundgiraffe.app.data.BackupManager
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.RecordChannels
import com.soundgiraffe.app.data.RecordFormat
import com.soundgiraffe.app.data.RecordOptions
import com.soundgiraffe.app.data.RecordingManager
import com.soundgiraffe.app.data.RecordingState
import com.soundgiraffe.app.data.SkinPaletteCodec
import com.soundgiraffe.app.data.WszSkinCodec
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.SKIN_CUSTOM
import com.soundgiraffe.app.ui.theme.rememberSkinColors
import com.soundgiraffe.app.ui.theme.skinOptions
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val SUPPORTED_FORMATS = listOf(".mp3", ".flac", ".ogg", ".opus", ".m4a", ".aac", ".wav", ".wma")
private const val MAX_SKIN_FILE_BYTES = 256 * 1024

@Composable
fun SettingsScreen(
    repository: LibraryRepository,
    onSkinChanged: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var currentMode by remember { mutableStateOf(repository.skinMode()) }
    var customSkin by remember { mutableStateOf(repository.customSkin()) }
    var syncedSkins by remember { mutableStateOf(repository.customSkins()) }
    var skinStatus by remember { mutableStateOf("") }
    var backupStatus by remember { mutableStateOf("") }
    var autoLyrics by remember { mutableStateOf(repository.autoLyricsEnabled()) }
    var recordFormat by remember { mutableStateOf(RecordFormat.Wav16) }
    var recordSampleRate by remember { mutableStateOf(44_100) }
    var recordChannels by remember { mutableStateOf(RecordChannels.Stereo) }
    var recordingStatus by remember { mutableStateOf("") }
    var recordingState by remember {
        mutableStateOf(
            RecordingState(
                isRecording = RecordingManager.isRecording(),
                elapsedMs = RecordingManager.elapsedMs(),
                options = RecordOptions(
                    format = recordFormat,
                    sampleRate = recordSampleRate,
                    channels = recordChannels,
                ),
            ),
        )
    }
    val recordPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) {
            val options = RecordOptions(
                format = recordFormat,
                sampleRate = recordSampleRate,
                channels = recordChannels,
            )
            RecordingManager.startRecording(context, options) { recordingState = it }
        } else {
            recordingState = recordingState.copy(
                isRecording = false,
                error = "Microphone permission denied",
            )
        }
    }
    LaunchedEffect(recordingState.isRecording) {
        while (recordingState.isRecording) {
            val active = RecordingManager.isRecording()
            recordingState = recordingState.copy(
                isRecording = active,
                elapsedMs = RecordingManager.elapsedMs(),
            )
            if (!active) break
            delay(250)
        }
    }
    val customColors = rememberSkinColors(SKIN_CUSTOM, customSkin)
    val swatches = listOf(
        "chrome" to customColors.chrome,
        "panel" to customColors.panel,
        "raised" to customColors.raised,
        "lcd_bg" to customColors.lcd_bg,
        "lcd_fg" to customColors.lcd_fg,
        "accent" to customColors.accent,
        "text" to customColors.text,
        "bevel_light" to customColors.bevel_light,
        "bevel_dark" to customColors.bevel_dark,
    )
    val skinFileLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) {
            skinStatus = "Load cancelled"
        } else {
            scope.launch {
                skinStatus = "Loading skin…"
                val outcome = withContext(Dispatchers.IO) {
                    runCatching {
                        if (isSkinArchive(context, uri)) {
                            WszSkinCodec.loadWsz(context, uri)
                                ?: throw IOException("Not a valid .wsz/.zip skin archive")
                        } else {
                            val text = readBoundedSkinText(context, uri)
                            SkinPaletteCodec.parse(text)
                                ?: throw IOException("Not a valid .sgskin palette")
                        }
                    }
                }
                outcome.fold(
                    onSuccess = { palette ->
                        repository.addCustomSkin(palette)
                        repository.setSkinMode(SKIN_CUSTOM)
                        customSkin = palette
                        currentMode = SKIN_CUSTOM
                        syncedSkins = repository.customSkins()
                        skinStatus = "Loaded ${palette.name}"
                        onSkinChanged()
                    },
                    onFailure = { error ->
                        skinStatus = "Load failed: ${error.message ?: "could not read skin file"}"
                    },
                )
            }
        }
    }
    val exportBackupLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json"),
    ) { uri ->
        if (uri == null) {
            backupStatus = "Export cancelled"
        } else {
            scope.launch {
                backupStatus = "Exporting backup…"
                val outcome = withContext(Dispatchers.IO) {
                    runCatching {
                        val json = BackupManager.exportBackupJson(
                            repository = repository,
                            context = context,
                            includeSecrets = false,
                        )
                        BackupManager.writeBackupToUri(context, uri, json)
                    }
                }
                outcome.fold(
                    onSuccess = { backupStatus = "Backup exported" },
                    onFailure = { error ->
                        backupStatus = "Export failed: ${error.message ?: "could not write backup file"}"
                    },
                )
            }
        }
    }
    val importBackupLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) {
            backupStatus = "Import cancelled"
        } else {
            scope.launch {
                backupStatus = "Importing backup…"
                val outcome = withContext(Dispatchers.IO) {
                    runCatching {
                        val text = BackupManager.readBackupFromUri(context, uri)
                        BackupManager.importBackupJson(repository, context, text)
                    }
                }
                outcome.fold(
                    onSuccess = { summary ->
                        syncedSkins = repository.customSkins()
                        backupStatus = buildString {
                            append("Imported ")
                            append(summary.playlists).append(" playlists, ")
                            append(summary.radioStations).append(" stations, ")
                            append(summary.skins).append(" skins, ")
                            append(summary.tracks).append(" track stats")
                            if (summary.hasLastFm) append(", Last.fm")
                        }
                    },
                    onFailure = { error ->
                        backupStatus = "Import failed: ${error.message ?: "could not read backup file"}"
                    },
                )
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = "SKIN / THEME",
            style = MaterialTheme.typography.titleMedium,
            color = colors.text,
            letterSpacing = 2.sp,
        )
        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(8.dp)) {
                for ((label, value) in skinOptions()) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = currentMode.equals(value, ignoreCase = true),
                            onClick = {
                                repository.setSkinMode(value)
                                currentMode = value
                                onSkinChanged()
                            },
                        )
                        Text(label, style = MaterialTheme.typography.bodyLarge)
                    }
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(
                    text = "Synced / Imported skins (.sgskin, .wsz, .zip)",
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.text,
                )
                if (syncedSkins.isEmpty()) {
                    Text(
                        text = "No synced or imported skins yet.",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                } else {
                    Column(modifier = Modifier.fillMaxWidth().padding(top = 4.dp)) {
                        for (palette in syncedSkins) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                RadioButton(
                                    selected = currentMode.equals(SKIN_CUSTOM, ignoreCase = true) &&
                                        customSkin.name == palette.name,
                                    onClick = {
                                        repository.setCustomSkin(palette)
                                        repository.setSkinMode(SKIN_CUSTOM)
                                        customSkin = palette
                                        currentMode = SKIN_CUSTOM
                                        onSkinChanged()
                                    },
                                )
                                Column {
                                    Text(
                                        text = palette.name,
                                        style = MaterialTheme.typography.bodyLarge,
                                        color = colors.text,
                                    )
                                    if (palette.author.isNotBlank()) {
                                        Text(
                                            text = palette.author,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = colors.text,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                TextButton(
                    onClick = {
                        skinFileLauncher.launch(
                            arrayOf(
                                "application/zip",
                                "application/x-zip-compressed",
                                "application/octet-stream",
                                "application/json",
                                "text/plain",
                                "*/*",
                            ),
                        )
                    },
                    modifier = Modifier.padding(top = 4.dp),
                ) {
                    Text("Load .sgskin / .json / .wsz / .zip file")
                }
                if (skinStatus.isNotBlank()) {
                    Text(
                        text = skinStatus,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(
                    text = "Custom skin from sync: ${customSkin.name}",
                    style = MaterialTheme.typography.titleSmall,
                )
                Text(
                    text = "Skins are shared with the desktop .sgskin palette format. " +
                        "Sync with the desktop to receive the active custom palette.",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    swatches.forEach { (name, color) ->
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Box(
                                modifier = Modifier
                                    .size(28.dp)
                                    .background(color)
                                    .border(1.dp, colors.bevel_dark),
                            )
                            Text(name.take(5), style = MaterialTheme.typography.labelSmall)
                        }
                    }
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Lyrics",
                            style = MaterialTheme.typography.titleSmall,
                            color = colors.text,
                        )
                        Text(
                            text = "Automatically fetch lyrics when the track changes " +
                                "(cache, .lrc sidecar, ID3 USLT, LRCLIB, lyrics.ovh).",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.text,
                            modifier = Modifier.padding(top = 4.dp),
                        )
                    }
                    Switch(
                        checked = autoLyrics,
                        onCheckedChange = { enabled ->
                            autoLyrics = enabled
                            repository.setAutoLyricsEnabled(enabled)
                        },
                    )
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(
                    text = "Backup & Restore",
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.text,
                )
                Text(
                    text = "Export playlists, radio stations, skins and local track stats to a JSON " +
                        "file, or restore a previous SoundGiraffe backup.",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.text,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    TextButton(
                        onClick = {
                            exportBackupLauncher.launch("soundgiraffe-backup.json")
                        },
                    ) {
                        Text("Export Backup")
                    }
                    TextButton(
                        onClick = {
                            importBackupLauncher.launch(
                                arrayOf("application/json", "text/plain", "*/*"),
                            )
                        },
                    ) {
                        Text("Import Backup")
                    }
                }
                if (backupStatus.isNotBlank()) {
                    Text(
                        text = backupStatus,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(
                    text = "Audio Recorder",
                    style = MaterialTheme.typography.titleSmall,
                    color = colors.text,
                )
                Text(
                    text = "Record microphone audio as WAV or AAC .m4a saved in the app's " +
                        "recordings folder and added to the media library (10 min / 512 MiB cap).",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.text,
                    modifier = Modifier.padding(top = 4.dp),
                )
                val controlsEnabled = !recordingState.isRecording
                Text(
                    text = "Format",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.text,
                    modifier = Modifier.padding(top = 8.dp),
                )
                for ((format, label) in listOf(
                    RecordFormat.Wav16 to "WAV 16-bit",
                    RecordFormat.Wav24 to "WAV 24-bit",
                    RecordFormat.AacM4a to "AAC M4A",
                )) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = recordFormat == format,
                            enabled = controlsEnabled,
                            onClick = { recordFormat = format },
                        )
                        Text(
                            text = label,
                            style = MaterialTheme.typography.bodyMedium,
                            color = colors.text,
                        )
                    }
                }
                Text(
                    text = "Sample rate",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.text,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (rate in listOf(44_100, 48_000)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(
                                selected = recordSampleRate == rate,
                                enabled = controlsEnabled,
                                onClick = { recordSampleRate = rate },
                            )
                            Text(
                                text = "$rate Hz",
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.text,
                            )
                        }
                    }
                }
                Text(
                    text = "Channels",
                    style = MaterialTheme.typography.labelLarge,
                    color = colors.text,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    for (channels in listOf(RecordChannels.Mono, RecordChannels.Stereo)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(
                                selected = recordChannels == channels,
                                enabled = controlsEnabled,
                                onClick = { recordChannels = channels },
                            )
                            Text(
                                text = channelLabel(channels),
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.text,
                            )
                        }
                    }
                }
                val activeOptions = if (recordingState.isRecording) {
                    recordingState.options
                } else {
                    RecordOptions(
                        format = recordFormat,
                        sampleRate = recordSampleRate,
                        channels = recordChannels,
                    )
                }
                Text(
                    text = when {
                        recordingState.isRecording ->
                            "Recording ${recordFormatLabel(activeOptions.format)}, " +
                                "${activeOptions.sampleRate} Hz, " +
                                "${channelLabel(activeOptions.channels)} — " +
                                formatElapsed(recordingState.elapsedMs) +
                                formatRecordingBytes(recordingState.bytes)
                        recordingState.file != null && recordingState.error == null -> "Stopped"
                        else -> "Idle"
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text,
                    modifier = Modifier.padding(top = 8.dp),
                )
                Row(
                    modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    TextButton(
                        enabled = !recordingState.isRecording,
                        onClick = {
                            recordingStatus = ""
                            val granted = ContextCompat.checkSelfPermission(
                                context,
                                Manifest.permission.RECORD_AUDIO,
                            ) == PackageManager.PERMISSION_GRANTED
                            val options = RecordOptions(
                                format = recordFormat,
                                sampleRate = recordSampleRate,
                                channels = recordChannels,
                            )
                            if (granted) {
                                RecordingManager.startRecording(context, options) {
                                    recordingState = it
                                }
                            } else {
                                recordPermissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
                            }
                        },
                    ) {
                        Text("⏺ Start")
                    }
                    TextButton(
                        enabled = recordingState.isRecording,
                        onClick = {
                            val saved = RecordingManager.stopRecording()
                            recordingState = recordingState.copy(
                                isRecording = RecordingManager.isRecording(),
                                elapsedMs = RecordingManager.elapsedMs(),
                                file = saved ?: recordingState.file,
                                bytes = saved?.length() ?: recordingState.bytes,
                            )
                            recordingStatus = if (saved != null) {
                                "Recording saved"
                            } else {
                                "Recording stopped"
                            }
                        },
                    ) {
                        Text("⏹ Stop")
                    }
                    TextButton(
                        enabled = recordingState.isRecording,
                        onClick = {
                            val cancelled = RecordingManager.cancelRecording()
                            recordingState = recordingState.copy(
                                isRecording = RecordingManager.isRecording(),
                                elapsedMs = RecordingManager.elapsedMs(),
                                file = null,
                                bytes = 0L,
                            )
                            recordingStatus = if (cancelled) {
                                "Recording cancelled"
                            } else {
                                recordingStatus
                            }
                        },
                    ) {
                        Text("✕ Cancel")
                    }
                }
                if (recordingStatus.isNotBlank()) {
                    Text(
                        text = recordingStatus,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                val savedFile = recordingState.file
                if (!recordingState.isRecording && savedFile != null) {
                    Text(
                        text = "Saved: ${savedFile.absolutePath}",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                val recordingError = recordingState.error
                if (!recordingError.isNullOrBlank()) {
                    Text(
                        text = "Error: $recordingError",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text("Android Auto", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = "SoundGiraffe exposes a media browse tree through PlaybackService " +
                        "and a Car App service for Android Auto. Connect a phone with Android Auto " +
                        "or launch the Desktop Head Unit (DHU) to browse library, web radio, " +
                        "now playing and equalizer presets while driving.",
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }

        Surface(
            color = colors.panel,
            border = androidx.compose.foundation.BorderStroke(1.dp, colors.bevel_dark),
            shape = RoundedCornerShape(3.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text("Supported formats", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = SUPPORTED_FORMATS.joinToString("  "),
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(top = 4.dp),
                )
                Text(
                    text = "Decoding depends on the device's Media3/ExoPlayer codec support. " +
                        "Web radio streams use HTTP/HTTPS MP3, AAC and Ogg.",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(top = 4.dp),
                )
            }
        }
    }
}

private fun formatElapsed(elapsedMs: Long): String {
    val totalSeconds = (elapsedMs / 1000L).coerceAtLeast(0L)
    val minutes = totalSeconds / 60L
    val seconds = totalSeconds % 60L
    return "${minutes.toString().padStart(2, '0')}:${seconds.toString().padStart(2, '0')}"
}

private fun recordFormatLabel(format: RecordFormat): String = when (format) {
    RecordFormat.Wav16 -> "WAV 16-bit"
    RecordFormat.Wav24 -> "WAV 24-bit"
    RecordFormat.AacM4a -> "AAC M4A"
}

private fun channelLabel(channels: RecordChannels): String = when (channels) {
    RecordChannels.Mono -> "Mono"
    RecordChannels.Stereo -> "Stereo"
}

private fun formatRecordingBytes(bytes: Long): String {
    if (bytes <= 0L) return ""
    return if (bytes < 1024L * 1024L) {
        String.format(java.util.Locale.US, " (%.1f KiB)", bytes / 1024.0)
    } else {
        String.format(java.util.Locale.US, " (%.1f MiB)", bytes / (1024.0 * 1024.0))
    }
}

private fun skinDisplayName(context: Context, uri: Uri): String {
    try {
        context.contentResolver.query(
            uri,
            arrayOf(OpenableColumns.DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) {
                val column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (column >= 0) {
                    val name = cursor.getString(column)
                    if (!name.isNullOrBlank()) return name
                }
            }
        }
    } catch (_: Exception) {
    }
    return uri.lastPathSegment.orEmpty()
}

private fun isSkinArchive(context: Context, uri: Uri): Boolean {
    val name = skinDisplayName(context, uri).lowercase()
    if (name.endsWith(".wsz") || name.endsWith(".zip")) return true
    if (name.endsWith(".sgskin") || name.endsWith(".json")) return false
    val mime = try {
        context.contentResolver.getType(uri)?.lowercase().orEmpty()
    } catch (_: Exception) {
        ""
    }
    if (mime == "application/zip" ||
        mime == "application/x-zip-compressed" ||
        mime == "application/x-wsz"
    ) {
        return true
    }
    val magic = try {
        context.contentResolver.openInputStream(uri)?.use { input ->
            val buffer = ByteArray(4)
            val read = input.read(buffer)
            if (read >= 4) buffer else null
        }
    } catch (_: Exception) {
        null
    }
    if (magic == null) return false
    if (magic[0] != 'P'.code.toByte() || magic[1] != 'K'.code.toByte()) return false
    val b2 = magic[2].toInt() and 0xff
    val b3 = magic[3].toInt() and 0xff
    return (b2 == 3 && b3 == 4) || (b2 == 5 && b3 == 6) || (b2 == 7 && b3 == 8)
}

private fun readBoundedSkinText(context: Context, uri: Uri): String {
    val input = context.contentResolver.openInputStream(uri)
        ?: throw IOException("Could not open skin file")
    val bytes = input.use { stream ->
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        var total = 0
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_SKIN_FILE_BYTES) {
                throw IOException("Skin file is larger than 256 KiB")
            }
            output.write(buffer, 0, read)
        }
        output.toByteArray()
    }
    return String(bytes, Charsets.UTF_8).removePrefix("\uFEFF")
}
