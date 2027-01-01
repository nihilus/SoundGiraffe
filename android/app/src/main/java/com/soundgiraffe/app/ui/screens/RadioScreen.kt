package com.soundgiraffe.app.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.SyncClient
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import com.soundgiraffe.app.ui.playStation
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.UUID

@Composable
fun RadioScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    var stations by remember { mutableStateOf(repository.radioStations()) }
    var favorites by remember { mutableStateOf(repository.radioFavorites()) }
    var onlyFavorites by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var tag by remember { mutableStateOf("") }
    var results by remember { mutableStateOf(emptyList<RadioStation>()) }
    var busy by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    var showAdd by remember { mutableStateOf(false) }
    var newName by remember { mutableStateOf("") }
    var newUrl by remember { mutableStateOf("") }
    var newGenre by remember { mutableStateOf("") }
    var newCountry by remember { mutableStateOf("") }

    fun addStation(station: RadioStation) {
        if (stations.any { it.url == station.url }) {
            status = "Already saved: ${station.name}"
            return
        }
        val updated = stations + station
        repository.saveRadioStations(updated)
        stations = updated
        status = "Added ${station.name}"
        val config = repository.syncConfig()
        if (config.host.isNotBlank() && config.token.isNotBlank()) {
            scope.launch(Dispatchers.IO) {
                runCatching { SyncClient(config).pushStation(station) }
            }
        }
    }

    fun searchRadioBrowser() {
        scope.launch {
            busy = true
            error = ""
            status = ""
            try {
                val found = withContext(Dispatchers.IO) { repository.radioBrowserSearch(query, tag) }
                results = found
                status = "${found.size} stations from Radio Browser"
            } catch (e: Exception) {
                results = emptyList()
                error = e.message ?: "Radio Browser search failed"
            } finally {
                busy = false
            }
        }
    }

    Column(modifier = modifier.fillMaxSize()) {
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            label = { Text("Station name") },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        )
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = tag,
                onValueChange = { tag = it },
                label = { Text("Genre / tag") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = if (busy) "Searching…" else "Search",
                onClick = { searchRadioBrowser() },
                enabled = !busy,
                icon = Icons.Filled.Search,
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FilterChip(
                selected = !onlyFavorites,
                onClick = { onlyFavorites = false; results = emptyList() },
                label = { Text("All stations") },
            )
            FilterChip(
                selected = onlyFavorites,
                onClick = { onlyFavorites = true; results = emptyList() },
                label = { Text("Favorites") },
            )
            WinampBevelButton(
                label = "Add station",
                onClick = { showAdd = true },
                icon = Icons.Filled.Add,
            )
        }
        if (status.isNotBlank()) {
            Text(
                text = status,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }
        if (error.isNotBlank()) {
            Text(
                text = error,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.error,
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }

        when {
            results.isNotEmpty() -> {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(label = "Back to my stations", onClick = { results = emptyList() })
                }
                LazyColumn(
                    modifier = Modifier.fillMaxSize().weight(1f),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    items(results, key = { it.url }) { station ->
                        StationRow(
                            station = station,
                            favorite = station.id in favorites,
                            showAdd = stations.none { it.url == station.url },
                            onPlay = { playStation(controller, station) },
                            onToggleFavorite = { favorites = repository.toggleRadioFavorite(station.id) },
                            onAdd = { addStation(station) },
                            onDelete = null,
                        )
                    }
                }
            }
            else -> {
                val visible = if (onlyFavorites) stations.filter { it.id in favorites } else stations
                LazyColumn(
                    modifier = Modifier.fillMaxSize().weight(1f),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    if (visible.isEmpty()) {
                        item {
                            Text("No stations yet. Add one or search Radio Browser.")
                        }
                    }
                    items(visible, key = { it.id }) { station ->
                        StationRow(
                            station = station,
                            favorite = station.id in favorites,
                            showAdd = false,
                            onPlay = { playStation(controller, station) },
                            onToggleFavorite = { favorites = repository.toggleRadioFavorite(station.id) },
                            onAdd = {},
                            onDelete = {
                                val updated = stations.filterNot { it.id == station.id }
                                repository.saveRadioStations(updated)
                                stations = updated
                                status = "Removed ${station.name}"
                            },
                        )
                    }
                }
            }
        }
    }

    if (showAdd) {
        AlertDialog(
            onDismissRequest = { showAdd = false },
            title = { Text("Add web radio station") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedTextField(
                        value = newName,
                        onValueChange = { newName = it },
                        label = { Text("Name") },
                        singleLine = true,
                    )
                    OutlinedTextField(
                        value = newUrl,
                        onValueChange = { newUrl = it },
                        label = { Text("Stream URL (http/https)") },
                        singleLine = true,
                    )
                    OutlinedTextField(
                        value = newGenre,
                        onValueChange = { newGenre = it },
                        label = { Text("Genre") },
                        singleLine = true,
                    )
                    OutlinedTextField(
                        value = newCountry,
                        onValueChange = { newCountry = it },
                        label = { Text("Country") },
                        singleLine = true,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val url = newUrl.trim()
                    if (newName.isNotBlank() && (url.startsWith("http://") || url.startsWith("https://"))) {
                        addStation(
                            RadioStation(
                                id = "custom:${UUID.randomUUID().toString().take(8)}",
                                name = newName.trim(),
                                url = url,
                                genre = newGenre.trim(),
                                country = newCountry.trim(),
                            ),
                        )
                        newName = ""
                        newUrl = ""
                        newGenre = ""
                        newCountry = ""
                        showAdd = false
                    } else {
                        error = "Enter a name and an http(s) stream URL"
                    }
                }) {
                    Text("Add")
                }
            },
            dismissButton = {
                TextButton(onClick = { showAdd = false }) { Text("Cancel") }
            },
        )
    }
}

@Composable
private fun StationRow(
    station: RadioStation,
    favorite: Boolean,
    showAdd: Boolean,
    onPlay: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAdd: () -> Unit,
    onDelete: (() -> Unit)?,
) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onToggleFavorite) {
            Icon(
                imageVector = if (favorite) Icons.Filled.Star else Icons.Outlined.StarBorder,
                contentDescription = if (favorite) "Remove favorite" else "Add favorite",
                tint = if (favorite) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = station.name,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = listOf(station.genre, station.country, "${station.bitrate} kbps".takeIf { station.bitrate > 0 })
                    .filter { !it.isNullOrBlank() }
                    .joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (showAdd) {
            WinampBevelButton(label = "Add", onClick = onAdd)
        }
        if (onDelete != null) {
            IconButton(onClick = onDelete) {
                Icon(Icons.Filled.Delete, contentDescription = "Delete ${station.name}")
            }
        }
        IconButton(onClick = onPlay) {
            Icon(Icons.Filled.PlayArrow, contentDescription = "Play ${station.name}")
        }
    }
}
