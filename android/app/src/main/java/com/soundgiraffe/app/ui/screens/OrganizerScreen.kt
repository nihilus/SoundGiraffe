package com.soundgiraffe.app.ui.screens

import android.media.MediaScannerConnection
import android.os.Environment
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.soundgiraffe.app.data.FileOrganizer
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.OrganizeItem
import com.soundgiraffe.app.data.OrganizePlan
import com.soundgiraffe.app.data.OrganizeReport
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

private const val DEFAULT_ORGANIZE_TEMPLATE = "<Artist>/<Album>/<Track> - <Title>"
private const val MAX_PREVIEW_ROWS = 100

@Composable
fun OrganizerScreen(
    repository: LibraryRepository,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val defaultFolder = remember(context) {
        val musicDir = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
            ?: File(context.filesDir, "Music")
        File(musicDir, "organized").absolutePath
    }
    var template by remember { mutableStateOf(DEFAULT_ORGANIZE_TEMPLATE) }
    var baseFolder by remember { mutableStateOf(defaultFolder) }
    var planned by remember { mutableStateOf<OrganizePlan?>(null) }
    var report by remember { mutableStateOf<OrganizeReport?>(null) }
    var actionErrors by remember { mutableStateOf<List<String>>(emptyList()) }
    var status by remember { mutableStateOf("Preview to plan file moves.") }
    var busy by remember { mutableStateOf(false) }
    var showConfirm by remember { mutableStateOf(false) }

    fun preview() {
        if (busy) return
        val templateValue = template.trim()
        val baseValue = baseFolder.trim()
        busy = true
        status = "Loading library…"
        actionErrors = emptyList()
        report = null
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                when {
                    baseValue.isBlank() -> OrganizePlan(emptyList(), listOf("Base folder is empty"))
                    templateValue.isBlank() -> OrganizePlan(emptyList(), listOf("Organize template is empty"))
                    else -> try {
                        val tracks = repository.loadLocalTracks()
                        FileOrganizer.plan(tracks, templateValue, File(baseValue))
                    } catch (e: Exception) {
                        OrganizePlan(emptyList(), listOf("Library scan failed: ${e.message ?: "unknown error"}"))
                    }
                }
            }
            planned = result
            actionErrors = result.errors
            busy = false
            status = when {
                result.items.isNotEmpty() -> "${result.items.size} move(s) planned"
                result.errors.isNotEmpty() -> "Preview failed"
                else -> "No files need moving"
            }
        }
    }

    fun executePlan(planToRun: OrganizePlan) {
        if (busy || planToRun.items.isEmpty()) return
        showConfirm = false
        busy = true
        status = "Moving files…"
        actionErrors = emptyList()
        report = null
        scope.launch {
            val outcome = withContext(Dispatchers.IO) {
                val executed = try {
                    FileOrganizer.execute(planToRun.items, dryRun = false)
                } catch (e: Exception) {
                    OrganizeReport(
                        moved = 0,
                        sidecarsMoved = 0,
                        skipped = 0,
                        errors = listOf("Move failed: ${e.message ?: "unknown error"}"),
                    )
                }
                val scanPaths = if (executed.moved > 0) {
                    planToRun.items
                        .filter { !it.source.exists() && it.destination.isFile }
                        .flatMap { item ->
                            listOfNotNull(
                                item.destination,
                                item.sidecarDestination?.takeIf { it.isFile },
                            )
                        }
                        .map { it.absolutePath }
                } else {
                    emptyList()
                }
                executed to scanPaths
            }
            val executed = outcome.first
            report = executed
            actionErrors = executed.errors
            busy = false
            status = "Moved ${executed.moved} file(s), ${executed.sidecarsMoved} lyric sidecar(s), " +
                "skipped ${executed.skipped}"
            if (outcome.second.isNotEmpty()) {
                MediaScannerConnection.scanFile(context, outcome.second.toTypedArray(), null, null)
            }
            if (executed.moved > 0) planned = null
        }
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        LcdPanel(
            title = "File Organizer",
            subtitle = "Template: $template",
            status = status,
            readout = report?.let { "MOVED ${it.moved} / LYRICS ${it.sidecarsMoved} / SKIPPED ${it.skipped}" }
                ?: planned?.let { "PLANNED ${it.items.size}" }
                ?: "IDLE",
        )
        OutlinedTextField(
            value = template,
            onValueChange = {
                template = it
                planned = null
            },
            label = { Text("Template") },
            supportingText = {
                Text("Placeholders: <Artist> <AlbumArtist> <Album> <Title> <Track> <Year> <Genre> <Disc>")
            },
            singleLine = true,
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = baseFolder,
            onValueChange = {
                baseFolder = it
                planned = null
            },
            label = { Text("Base folder") },
            singleLine = true,
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WinampBevelButton(
                label = "Preview",
                onClick = { preview() },
                enabled = !busy,
                active = planned != null,
            )
            WinampBevelButton(
                label = "Execute",
                onClick = { showConfirm = true },
                enabled = !busy && planned?.items?.isNotEmpty() == true,
            )
        }
        val currentPlan = planned
        if (currentPlan != null) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(colors.raised, MaterialTheme.shapes.medium)
                    .padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = "Planned moves (${currentPlan.items.size})",
                    color = colors.accent,
                    style = MaterialTheme.typography.titleSmall,
                )
                if (currentPlan.items.isEmpty()) {
                    Text(
                        text = "No files to move.",
                        color = colors.text.copy(alpha = 0.72f),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                currentPlan.items.take(MAX_PREVIEW_ROWS).forEach { item ->
                    PlannedMoveRow(item)
                }
                if (currentPlan.items.size > MAX_PREVIEW_ROWS) {
                    Text(
                        text = "Showing first $MAX_PREVIEW_ROWS of ${currentPlan.items.size} moves.",
                        color = colors.text.copy(alpha = 0.72f),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
        report?.let { lastReport ->
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(colors.raised, MaterialTheme.shapes.medium)
                    .padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = "Last run",
                    color = colors.accent,
                    style = MaterialTheme.typography.titleSmall,
                )
                Text(
                    text = "Moved ${lastReport.moved}, lyric sidecars ${lastReport.sidecarsMoved}, " +
                        "skipped ${lastReport.skipped}",
                    color = colors.text,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        if (actionErrors.isNotEmpty()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(colors.raised, MaterialTheme.shapes.medium)
                    .padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Text(
                    text = "Errors (${actionErrors.size})",
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.titleSmall,
                )
                actionErrors.take(MAX_PREVIEW_ROWS).forEach { error ->
                    Text(
                        text = error,
                        color = MaterialTheme.colorScheme.error,
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (actionErrors.size > MAX_PREVIEW_ROWS) {
                    Text(
                        text = "Showing first $MAX_PREVIEW_ROWS of ${actionErrors.size} errors.",
                        color = colors.text.copy(alpha = 0.72f),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        }
    }

    if (showConfirm) {
        val pending = planned
        AlertDialog(
            onDismissRequest = { showConfirm = false },
            title = { Text("Move files?") },
            text = {
                Text(
                    "Move ${pending?.items?.size ?: 0} file(s) and matching .lrc sidecars into " +
                        "${baseFolder.trim()}? Existing files are never overwritten.",
                )
            },
            confirmButton = {
                TextButton(onClick = { if (pending != null) executePlan(pending) }) {
                    Text("Move")
                }
            },
            dismissButton = {
                TextButton(onClick = { showConfirm = false }) {
                    Text("Cancel")
                }
            },
            containerColor = colors.raised,
            titleContentColor = colors.text,
            textContentColor = colors.text,
        )
    }
}

@Composable
private fun PlannedMoveRow(item: OrganizeItem) {
    val colors = LocalSkinColors.current
    Column(modifier = Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
        Text(
            text = "${item.source.absolutePath}  ->  ${item.destination.absolutePath}",
            color = colors.text,
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (item.sidecarSource != null && item.sidecarDestination != null) {
            Text(
                text = "Lyrics: ${item.sidecarSource.name} -> ${item.sidecarDestination.name}",
                color = colors.accent,
                fontFamily = FontFamily.Monospace,
                fontSize = 10.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
