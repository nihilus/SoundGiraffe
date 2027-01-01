package com.soundgiraffe.app.ui.screens

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.QueueState
import com.soundgiraffe.app.data.QueueStore
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun QueueScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    var queue by remember { mutableStateOf(QueueStore.load(context)) }
    var labels by remember { mutableStateOf(emptyMap<String, String>()) }
    var status by remember { mutableStateOf("") }

    LaunchedEffect(repository) {
        val loaded = withContext(Dispatchers.IO) {
            val map = LinkedHashMap<String, String>()
            runCatching { repository.loadLocalTracks() }.getOrDefault(emptyList()).forEach { track ->
                val artist = track.artist.trim()
                map[track.id] = if (artist.isEmpty()) track.title else "${track.title} — $artist"
            }
            runCatching { repository.radioStations() }.getOrDefault(emptyList()).forEach { station ->
                map.putIfAbsent(station.id, station.name.ifBlank { station.id })
            }
            map
        }
        labels = loaded
    }

    fun apply(next: QueueState, message: String) {
        val normalized = QueueStore.normalize(next)
        queue = normalized
        QueueStore.save(context, normalized)
        status = message
    }

    fun clearQueue() {
        queue = QueueState()
        QueueStore.clear(context)
        status = "Queue cleared"
    }

    fun capturePlayerQueue() {
        val ctrl = controller
        if (ctrl == null) {
            status = "Player is not connected"
            return
        }
        val ids = (0 until ctrl.mediaItemCount).map { ctrl.getMediaItemAt(it).mediaId }
        if (ids.isEmpty()) {
            status = "Player queue is empty"
            return
        }
        apply(
            QueueState(
                mediaIds = ids,
                currentIndex = ctrl.currentMediaItemIndex,
                positionMs = ctrl.currentPosition.coerceAtLeast(0L),
                shuffle = ctrl.shuffleModeEnabled,
                repeatMode = ctrl.repeatMode,
                volume = ctrl.volume,
            ),
            "Loaded ${ids.size} item(s) from player",
        )
    }

    val itemCount = queue.mediaIds.size
    val subtitle = if (itemCount == 0) {
        "Empty queue"
    } else {
        "$itemCount item${if (itemCount == 1) "" else "s"} · ${queue.currentIndex + 1} current"
    }

    Column(
        modifier = modifier.fillMaxSize().padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LcdPanel(
            title = "PLAYBACK QUEUE",
            subtitle = subtitle,
            status = status,
        )
        Text(
            text = "Queue edits are saved as a pending queue in playback preferences. " +
                "The active player picks them up on its next start or after the app is reopened.",
            style = MaterialTheme.typography.labelSmall,
            color = colors.text.copy(alpha = 0.72f),
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WinampBevelButton(
                label = "Read Player Queue",
                onClick = { capturePlayerQueue() },
                enabled = controller != null,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Clear",
                onClick = { clearQueue() },
                enabled = itemCount > 0,
                modifier = Modifier.weight(1f),
            )
        }
        LazyColumn(
            modifier = Modifier.fillMaxWidth().weight(1f),
            contentPadding = PaddingValues(bottom = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (itemCount == 0) {
                item(key = "empty-queue") {
                    Text(
                        text = "The pending queue is empty. Use Read Player Queue to capture the active queue.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text.copy(alpha = 0.72f),
                    )
                }
            }
            itemsIndexed(
                items = queue.mediaIds,
                key = { index, id -> "$index:$id" },
            ) { index, id ->
                val current = index == queue.currentIndex
                val label = labels[id] ?: id.ifBlank { "(unknown item)" }
                val shape = RoundedCornerShape(if (colors.squared) 2.dp else 10.dp)
                Surface(
                    color = if (current) {
                        colors.accent.copy(alpha = if (colors.isDark) 0.16f else 0.12f)
                    } else {
                        colors.raised
                    },
                    shape = shape,
                    border = BorderStroke(
                        1.dp,
                        if (current) colors.accent.copy(alpha = 0.85f) else colors.outline.copy(alpha = 0.8f),
                    ),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = "${index + 1}.",
                                style = MaterialTheme.typography.labelMedium,
                                color = colors.text.copy(alpha = 0.65f),
                            )
                            Text(
                                text = label,
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.text,
                                fontWeight = if (current) FontWeight.SemiBold else FontWeight.Normal,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            if (current) {
                                Text(
                                    text = "NOW PLAYING",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = colors.accent,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }
                        if (label != id && id.isNotBlank()) {
                            Text(
                                text = id,
                                style = MaterialTheme.typography.labelSmall,
                                color = colors.text.copy(alpha = 0.55f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            WinampBevelButton(
                                label = "Up",
                                onClick = {
                                    apply(
                                        QueueStore.moveState(queue, index, index - 1),
                                        "Moved up",
                                    )
                                },
                                enabled = index > 0,
                                modifier = Modifier.weight(1f),
                            )
                            WinampBevelButton(
                                label = "Down",
                                onClick = {
                                    apply(
                                        QueueStore.moveState(queue, index, index + 1),
                                        "Moved down",
                                    )
                                },
                                enabled = index < itemCount - 1,
                                modifier = Modifier.weight(1f),
                            )
                            WinampBevelButton(
                                label = "Play Next",
                                onClick = {
                                    apply(
                                        QueueStore.playNextState(queue, index),
                                        "Moved after current track",
                                    )
                                },
                                enabled = itemCount > 1 && !current,
                                modifier = Modifier.weight(1.2f),
                            )
                            WinampBevelButton(
                                label = "Remove",
                                onClick = {
                                    apply(
                                        QueueStore.removeAtState(queue, index),
                                        "Removed from queue",
                                    )
                                },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }
    }
}
