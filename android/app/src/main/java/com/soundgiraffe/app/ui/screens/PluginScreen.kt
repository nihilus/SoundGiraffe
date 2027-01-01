package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.soundgiraffe.app.data.DuplicateFinder
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.PluginEngine
import com.soundgiraffe.app.data.PluginManifest
import com.soundgiraffe.app.data.PluginResult
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val MAX_PLUGIN_FILE_BYTES = 64 * 1024
private const val PLUGIN_PREFS = "plugins"
private const val PLUGIN_ENABLED_KEY = "enabled_plugins"

private data class ImportedPlugin(
    val fileName: String,
    val name: String,
    val enabled: Boolean,
)

private fun PluginManifest.isRunnableKind(): Boolean {
    val normalized = kind.trim().lowercase(Locale.ROOT)
    return normalized == "declarative" || normalized == "builtin"
}

@Composable
fun PluginScreen(
    repository: LibraryRepository,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    val scope = rememberCoroutineScope()
    val prefs = remember(context) {
        context.getSharedPreferences(PLUGIN_PREFS, Context.MODE_PRIVATE)
    }
    val pluginsDir = remember(context) { File(context.filesDir, "plugins") }
    val builtinList = remember { PluginEngine.builtins() }
    var manifests by remember { mutableStateOf<List<PluginManifest>>(emptyList()) }
    var storedEnabled by remember {
        mutableStateOf<Set<String>?>(prefs.getStringSet(PLUGIN_ENABLED_KEY, null)?.toSet())
    }
    var results by remember { mutableStateOf<List<PluginResult>>(emptyList()) }
    var status by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    val allPlugins = builtinList + manifests

    fun defaultEnabled(plugins: List<PluginManifest>): Set<String> =
        plugins.filter { it.isRunnableKind() && it.enabled }.map { it.name }.toSet()

    fun isEnabled(plugin: PluginManifest): Boolean {
        if (!plugin.isRunnableKind()) return false
        val stored = storedEnabled
        return if (stored == null) plugin.enabled else plugin.name in stored
    }

    fun setEnabled(plugin: PluginManifest, enabled: Boolean) {
        if (!plugin.isRunnableKind()) return
        val current = storedEnabled ?: defaultEnabled(allPlugins)
        val updated = if (enabled) current + plugin.name else current - plugin.name
        storedEnabled = updated
        prefs.edit().putStringSet(PLUGIN_ENABLED_KEY, updated).apply()
    }

    fun runEnabledPlugins() {
        if (busy) return
        val active = allPlugins.filter { isEnabled(it) }
        if (active.isEmpty()) {
            results = emptyList()
            status = "No enabled plugins"
            return
        }
        busy = true
        status = "Running ${active.size} plugin(s)…"
        scope.launch {
            val outcome = withContext(Dispatchers.IO) {
                runCatching {
                    val tracks = repository.loadLocalTracks()
                    val duplicateGroups = runCatching { DuplicateFinder.findDuplicates(tracks) }
                        .getOrDefault(emptyList())
                    active.map { plugin -> PluginEngine.run(plugin, tracks, duplicateGroups) }
                }
            }
            busy = false
            val pluginResults = outcome.getOrNull()
            if (pluginResults == null) {
                results = emptyList()
                status = "Run failed: ${outcome.exceptionOrNull()?.message ?: "could not load library"}"
            } else {
                results = pluginResults
                val lineCount = pluginResults.sumOf { it.lines.size }
                val errorCount = pluginResults.count { it.error != null }
                status = buildString {
                    append("Ran ${pluginResults.size} plugin(s), $lineCount line(s)")
                    if (errorCount > 0) append(", $errorCount error(s)")
                }
            }
        }
    }

    val loadLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) {
            status = "Load cancelled"
        } else {
            scope.launch {
                busy = true
                status = "Loading plugin…"
                val outcome = withContext(Dispatchers.IO) {
                    runCatching { importPluginFile(context, pluginsDir, uri) }
                }
                val imported = outcome.getOrNull()
                if (imported == null) {
                    busy = false
                    status = "Load failed: " +
                        (outcome.exceptionOrNull()?.message ?: "could not read plugin file")
                } else {
                    val loaded = withContext(Dispatchers.IO) {
                        runCatching { PluginEngine.loadManifests(pluginsDir) }
                            .getOrDefault(emptyList())
                    }
                    manifests = loaded
                    if (imported.enabled) {
                        val current = storedEnabled ?: defaultEnabled(builtinList + loaded)
                        val updated = current + imported.name
                        storedEnabled = updated
                        prefs.edit().putStringSet(PLUGIN_ENABLED_KEY, updated).apply()
                    }
                    busy = false
                    status = "Loaded ${imported.name} from ${imported.fileName}"
                }
            }
        }
    }

    LaunchedEffect(context) {
        val loaded = withContext(Dispatchers.IO) {
            runCatching { PluginEngine.loadManifests(pluginsDir) }.getOrDefault(emptyList())
        }
        manifests = loaded
        if (storedEnabled == null) {
            val defaults = defaultEnabled(builtinList + loaded)
            storedEnabled = defaults
            prefs.edit().putStringSet(PLUGIN_ENABLED_KEY, defaults).apply()
        }
    }

    val enabledCount = allPlugins.count { isEnabled(it) }
    val cardShape = RoundedCornerShape(if (colors.squared) 3.dp else 18.dp)
    val lcdStatus = when {
        busy -> "WORKING"
        status.isNotBlank() -> status
        else -> "READY"
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        LcdPanel(
            title = "PLUGINS",
            subtitle = "${allPlugins.size} plugins · $enabledCount enabled",
            status = lcdStatus,
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WinampBevelButton(
                label = if (busy) "Working…" else "Run Enabled Plugins",
                onClick = { runEnabledPlugins() },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Load .sgplugin",
                onClick = {
                    loadLauncher.launch(
                        arrayOf("text/plain", "application/octet-stream", "*/*"),
                    )
                },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
        }

        if (status.isNotBlank()) {
            Text(
                text = status,
                style = MaterialTheme.typography.labelMedium,
                color = if (status.startsWith("Load failed") || status.startsWith("Run failed")) {
                    MaterialTheme.colorScheme.error
                } else {
                    colors.accent
                },
            )
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.panel,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
        ) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = "AVAILABLE PLUGINS",
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.text,
                    letterSpacing = 1.4.sp,
                )
                for (plugin in allPlugins) {
                    PluginRow(
                        plugin = plugin,
                        checked = isEnabled(plugin),
                        onCheckedChange = { checked -> setEnabled(plugin, checked) },
                    )
                }
            }
        }

        if (results.isNotEmpty()) {
            Text(
                text = "PLUGIN OUTPUT",
                style = MaterialTheme.typography.labelLarge,
                fontWeight = FontWeight.SemiBold,
                color = colors.text,
                letterSpacing = 1.4.sp,
            )
            for (result in results) {
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = cardShape,
                    color = colors.raised,
                    border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            text = result.plugin.ifBlank { "unnamed" },
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.text,
                        )
                        val error = result.error
                        if (error != null) {
                            Text(
                                text = "error: $error",
                                style = MaterialTheme.typography.bodySmall.copy(
                                    fontFamily = FontFamily.Monospace,
                                ),
                                color = MaterialTheme.colorScheme.error,
                            )
                        } else if (result.lines.isEmpty()) {
                            Text(
                                text = "(no output)",
                                style = MaterialTheme.typography.bodySmall,
                                color = colors.text.copy(alpha = 0.65f),
                            )
                        }
                        for (line in result.lines) {
                            Text(
                                text = line,
                                style = MaterialTheme.typography.bodySmall.copy(
                                    fontFamily = FontFamily.Monospace,
                                ),
                                color = colors.text.copy(alpha = 0.9f),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PluginRow(
    plugin: PluginManifest,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val colors = LocalSkinColors.current
    val runnable = plugin.isRunnableKind()
    val normalizedKind = plugin.kind.trim().lowercase(Locale.ROOT)
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = plugin.name.ifBlank { "unnamed" },
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.SemiBold,
                color = colors.text,
            )
            val detail = buildString {
                append(plugin.kind.ifBlank { "unknown" })
                if (plugin.version.isNotBlank()) append(" v${plugin.version}")
                if (plugin.action.isNotBlank()) append(" · ${plugin.action}")
                if (normalizedKind == "native") {
                    append(" · native plugins unsupported on Android")
                } else if (!runnable) {
                    append(" · unsupported kind")
                }
            }
            Text(
                text = detail,
                style = MaterialTheme.typography.labelSmall,
                color = colors.text.copy(alpha = 0.7f),
            )
        }
        Switch(
            checked = runnable && checked,
            onCheckedChange = onCheckedChange,
            enabled = runnable,
        )
    }
}

private fun importPluginFile(context: Context, pluginsDir: File, uri: Uri): ImportedPlugin {
    val bytes = readBoundedPluginBytes(context, uri)
    val text = String(bytes, Charsets.UTF_8).removePrefix("\uFEFF")
    if (text.isBlank()) throw IOException("Plugin file is empty")
    val map = PluginEngine.parseManifest(text)
    val name = map["name"]?.takeIf { it.isNotBlank() } ?: "unnamed"
    val kind = map["kind"].orEmpty().trim().lowercase(Locale.ROOT)
    val runnable = kind == "declarative" || kind == "builtin"
    val parsedEnabled = map["enabled"]?.let { it != "0" && it != "false" } ?: true
    if (!pluginsDir.exists() && !pluginsDir.mkdirs() && !pluginsDir.isDirectory) {
        throw IOException("Could not create plugin folder")
    }
    val fileName = safePluginFileName(queryDisplayName(context, uri), name)
    val target = File(pluginsDir, fileName)
    if (target.canonicalFile.parentFile != pluginsDir.canonicalFile) {
        throw IOException("Invalid plugin filename")
    }
    val temp = File.createTempFile("plugin-", ".tmp", pluginsDir)
    try {
        temp.writeBytes(bytes)
        if (target.exists() && !target.delete()) {
            throw IOException("Could not replace ${target.name}")
        }
        if (!temp.renameTo(target)) {
            throw IOException("Could not save ${target.name}")
        }
    } catch (e: Exception) {
        temp.delete()
        throw e
    }
    return ImportedPlugin(fileName, name, runnable && parsedEnabled)
}

private fun readBoundedPluginBytes(context: Context, uri: Uri): ByteArray {
    val input = context.contentResolver.openInputStream(uri)
        ?: throw IOException("Could not open plugin file")
    return input.use { stream ->
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        var total = 0
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read
            if (total > MAX_PLUGIN_FILE_BYTES) {
                throw IOException("Plugin file is larger than 64 KiB")
            }
            output.write(buffer, 0, read)
        }
        output.toByteArray()
    }
}

private fun queryDisplayName(context: Context, uri: Uri): String {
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

private fun safePluginFileName(displayName: String, fallbackName: String): String {
    val raw = displayName.substringAfterLast('/').substringAfterLast('\\').trim()
        .ifBlank { fallbackName }
    val sanitized = buildString {
        for (ch in raw) {
            val allowed = ch in 'a'..'z' ||
                ch in 'A'..'Z' ||
                ch in '0'..'9' ||
                ch == '.' ||
                ch == '-' ||
                ch == '_'
            append(if (allowed) ch else '_')
        }
    }.trim('.', ' ')
    val base = sanitized.ifBlank { "plugin" }
    return if (base.endsWith(".sgplugin")) base else "$base.sgplugin"
}
