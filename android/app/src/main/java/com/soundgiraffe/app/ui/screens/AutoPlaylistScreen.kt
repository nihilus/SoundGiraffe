package com.soundgiraffe.app.ui.screens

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
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.AutoPlaylist
import com.soundgiraffe.app.data.AutoPlaylistRules
import com.soundgiraffe.app.data.AutoPlaylistStore
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.ui.playTracks
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun AutoPlaylistScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current

    var tracks by remember { mutableStateOf(emptyList<Track>()) }
    var playlists by remember { mutableStateOf(emptyList<AutoPlaylist>()) }
    var editingId by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf("") }

    var name by remember { mutableStateOf("") }
    var artistContains by remember { mutableStateOf("") }
    var albumContains by remember { mutableStateOf("") }
    var genreContains by remember { mutableStateOf("") }
    var titleContains by remember { mutableStateOf("") }
    var minRatingText by remember { mutableStateOf("") }
    var yearFromText by remember { mutableStateOf("") }
    var yearToText by remember { mutableStateOf("") }
    var maxDurationText by remember { mutableStateOf("") }
    var limitText by remember { mutableStateOf("") }
    var shuffle by remember { mutableStateOf(false) }

    LaunchedEffect(repository) {
        val loaded = withContext(Dispatchers.IO) {
            val loadedTracks = runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList())
            val loadedPlaylists = runCatching { AutoPlaylistStore.load(context) }.getOrDefault(emptyList())
            loadedTracks to loadedPlaylists
        }
        tracks = loaded.first
        playlists = loaded.second
    }

    val draftRules = AutoPlaylistRules(
        artistContains = artistContains.trim(),
        albumContains = albumContains.trim(),
        genreContains = genreContains.trim(),
        titleContains = titleContains.trim(),
        minRating = minRatingText.trim().toIntOrNull()?.coerceIn(0, 5) ?: 0,
        yearFrom = yearFromText.trim().toIntOrNull()?.coerceAtLeast(0) ?: 0,
        yearTo = yearToText.trim().toIntOrNull()?.coerceAtLeast(0) ?: 0,
        maxDurationMs = maxDurationText.trim().toLongOrNull()?.coerceAtLeast(0L) ?: 0L,
        limit = limitText.trim().toIntOrNull()?.coerceAtLeast(0) ?: 0,
        shuffle = shuffle,
    )
    val preview = remember(tracks, draftRules) {
        AutoPlaylistStore.evaluate(draftRules, tracks)
    }

    fun clearForm() {
        editingId = null
        name = ""
        artistContains = ""
        albumContains = ""
        genreContains = ""
        titleContains = ""
        minRatingText = ""
        yearFromText = ""
        yearToText = ""
        maxDurationText = ""
        limitText = ""
        shuffle = false
    }

    fun editPlaylist(playlist: AutoPlaylist) {
        editingId = playlist.id
        name = playlist.name
        artistContains = playlist.rules.artistContains
        albumContains = playlist.rules.albumContains
        genreContains = playlist.rules.genreContains
        titleContains = playlist.rules.titleContains
        minRatingText = playlist.rules.minRating.takeIf { it > 0 }?.toString() ?: ""
        yearFromText = playlist.rules.yearFrom.takeIf { it > 0 }?.toString() ?: ""
        yearToText = playlist.rules.yearTo.takeIf { it > 0 }?.toString() ?: ""
        maxDurationText = playlist.rules.maxDurationMs.takeIf { it > 0L }?.toString() ?: ""
        limitText = playlist.rules.limit.takeIf { it > 0 }?.toString() ?: ""
        shuffle = playlist.rules.shuffle
        status = "Editing ${playlist.name}"
    }

    fun savePlaylist() {
        val trimmedName = name.trim()
        if (trimmedName.isEmpty()) {
            status = "Enter a name for the autoplaylist"
            return
        }
        val item = AutoPlaylist(
            id = editingId ?: AutoPlaylistStore.newId(),
            name = trimmedName,
            rules = draftRules,
        )
        val updated = AutoPlaylistStore.upsert(playlists, item)
        playlists = updated
        editingId = item.id
        AutoPlaylistStore.save(context, updated)
        val matchCount = AutoPlaylistStore.evaluate(item.rules, tracks).size
        status = "Saved $trimmedName ($matchCount matches)"
    }

    fun deletePlaylist(id: String) {
        val existing = playlists.firstOrNull { it.id == id }
        val updated = playlists.filterNot { it.id == id }
        playlists = updated
        AutoPlaylistStore.save(context, updated)
        if (editingId == id) clearForm()
        status = "Deleted ${existing?.name ?: "autoplaylist"}"
    }

    fun playMatches() {
        if (controller == null) {
            status = "Player is not connected"
            return
        }
        if (preview.isEmpty()) {
            status = "No tracks match these rules"
            return
        }
        playTracks(controller, repository, preview)
        status = "Playing ${preview.size} matched track${if (preview.size == 1) "" else "s"}"
    }

    val cardShape = RoundedCornerShape(if (colors.squared) 3.dp else 14.dp)

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LcdPanel(
            title = "AUTO PLAYLISTS",
            subtitle = "${playlists.size} saved · ${preview.size} matches",
            status = status,
        )

        Text(
            text = "SAVED AUTOPLAYLISTS",
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            color = colors.text.copy(alpha = 0.85f),
        )
        if (playlists.isEmpty()) {
            Text(
                text = "No saved autoplaylists yet. Fill in rules below and tap Save.",
                style = MaterialTheme.typography.bodySmall,
                color = colors.text.copy(alpha = 0.7f),
            )
        }
        playlists.forEach { playlist ->
            val count = AutoPlaylistStore.evaluate(playlist.rules, tracks).size
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                WinampBevelButton(
                    label = "${playlist.name} ($count)",
                    onClick = { editPlaylist(playlist) },
                    active = editingId == playlist.id,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "Delete",
                    onClick = { deletePlaylist(playlist.id) },
                )
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.raised,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
        ) {
            Column(
                modifier = Modifier.padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = if (editingId == null) "NEW AUTOPLAYLIST" else "EDIT AUTOPLAYLIST",
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.text.copy(alpha = 0.85f),
                )
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Name") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    text = "Rules are ANDed together. Blank text or 0 disables that rule.",
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.text.copy(alpha = 0.68f),
                )
                OutlinedTextField(
                    value = artistContains,
                    onValueChange = { artistContains = it },
                    label = { Text("Artist contains") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = albumContains,
                    onValueChange = { albumContains = it },
                    label = { Text("Album contains") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = genreContains,
                    onValueChange = { genreContains = it },
                    label = { Text("Genre contains") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = titleContains,
                    onValueChange = { titleContains = it },
                    label = { Text("Title contains") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedTextField(
                        value = minRatingText,
                        onValueChange = { minRatingText = it },
                        label = { Text("Min rating") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = yearFromText,
                        onValueChange = { yearFromText = it },
                        label = { Text("Year from") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = yearToText,
                        onValueChange = { yearToText = it },
                        label = { Text("Year to") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedTextField(
                        value = maxDurationText,
                        onValueChange = { maxDurationText = it },
                        label = { Text("Max duration (ms)") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedTextField(
                        value = limitText,
                        onValueChange = { limitText = it },
                        label = { Text("Limit") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Shuffle matches",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text,
                        modifier = Modifier.weight(1f),
                    )
                    Switch(
                        checked = shuffle,
                        onCheckedChange = { shuffle = it },
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = "Save",
                        onClick = { savePlaylist() },
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Play Matches",
                        onClick = { playMatches() },
                        enabled = preview.isNotEmpty() && controller != null,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = "New / Clear",
                        onClick = {
                            clearForm()
                            status = "Cleared rule editor"
                        },
                        modifier = Modifier.weight(1f),
                    )
                    if (editingId != null) {
                        WinampBevelButton(
                            label = "Delete",
                            onClick = { editingId?.let { deletePlaylist(it) } },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }

        Text(
            text = "PREVIEW — ${preview.size} MATCH${if (preview.size == 1) "" else "ES"}",
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.SemiBold,
            color = colors.text.copy(alpha = 0.85f),
        )
        if (preview.isEmpty()) {
            Text(
                text = "No tracks match the current rules.",
                style = MaterialTheme.typography.bodySmall,
                color = colors.text.copy(alpha = 0.7f),
            )
        } else {
            preview.take(12).forEach { track ->
                Text(
                    text = "${track.title} — ${track.artist}",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.text.copy(alpha = 0.85f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (preview.size > 12) {
                Text(
                    text = "…and ${preview.size - 12} more",
                    style = MaterialTheme.typography.labelSmall,
                    color = colors.text.copy(alpha = 0.65f),
                )
            }
        }
    }
}
