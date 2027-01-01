package com.soundgiraffe.app.ui.screens

import android.content.Context
import android.content.ContextWrapper
import android.net.Uri
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleOwner
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.PodcastClient
import com.soundgiraffe.app.data.PodcastEpisode
import com.soundgiraffe.app.data.PodcastFeed
import com.soundgiraffe.app.data.PodcastStore
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.rememberPlayerState
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private const val MAX_EPISODES = 100

private data class FeedUiState(
    val loading: Boolean = false,
    val feed: PodcastFeed? = null,
    val error: String = "",
    val lastRefreshMs: Long = 0L,
)

@Composable
fun PodcastScreen(
    repository: LibraryRepository,
    controller: MediaController?,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = LocalSkinColors.current
    val scope = rememberCoroutineScope()
    val playerState by rememberPlayerState(controller)

    var feedUrls by remember { mutableStateOf(emptyList<String>()) }
    var feedStates by remember { mutableStateOf(emptyMap<String, FeedUiState>()) }
    var expandedUrl by remember { mutableStateOf<String?>(null) }
    var newFeedUrl by remember { mutableStateOf("") }
    var loadingSubscriptions by remember { mutableStateOf(true) }
    var subscriptionsLoaded by remember { mutableStateOf(false) }
    var resumeVersion by remember { mutableIntStateOf(0) }
    var adding by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    var listenedUrls by remember { mutableStateOf(emptySet<String>()) }
    var downloadedFiles by remember { mutableStateOf(emptyMap<String, File>()) }
    var downloadingUrls by remember { mutableStateOf(emptySet<String>()) }

    val lifecycleOwner = remember(context) { context.findLifecycleOwner() }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) resumeVersion += 1
        }
        lifecycleOwner?.lifecycle?.addObserver(observer)
        onDispose { lifecycleOwner?.lifecycle?.removeObserver(observer) }
    }

    LaunchedEffect(repository) {
        val loaded = withContext(Dispatchers.IO) {
            runCatching { PodcastStore.loadFeedUrls(context) }.getOrDefault(emptyList())
        }
        val timestamps = withContext(Dispatchers.IO) {
            loaded.associateWith { url ->
                runCatching { PodcastStore.lastRefresh(context, url) }.getOrDefault(0L)
            }
        }
        feedUrls = loaded
        feedStates = timestamps
            .filterValues { it > 0L }
            .mapValues { (_, timestamp) -> FeedUiState(lastRefreshMs = timestamp) }
        expandedUrl = loaded.firstOrNull()
        loadingSubscriptions = false
        subscriptionsLoaded = true
    }

    fun refreshFeed(url: String, expand: Boolean) {
        val current = feedStates[url] ?: FeedUiState()
        if (current.loading) return
        feedStates = feedStates + (url to current.copy(loading = true, error = ""))
        if (expand) expandedUrl = url
        scope.launch {
            val outcome = fetchAndRecordFeed(context, url)
            if (url !in feedUrls) return@launch
            val latest = feedStates[url] ?: current
            val failure = outcome.exceptionOrNull()
            if (failure != null) {
                feedStates = feedStates + (url to latest.copy(
                    loading = false,
                    error = failure.message ?: "Failed to load feed",
                ))
            } else {
                val (feed, refreshedAt) = outcome.getOrThrow()
                val episodeUrls = feed.episodes
                    .map { it.url.trim() }
                    .filter { it.isNotEmpty() }
                    .distinct()
                val flags = withContext(Dispatchers.IO) {
                    val listened = episodeUrls.filter { PodcastClient.isEpisodeListened(context, it) }.toSet()
                    val files = LinkedHashMap<String, File>()
                    for (episodeUrl in episodeUrls) {
                        PodcastClient.cachedEpisodeFile(context, episodeUrl)?.let { files[episodeUrl] = it }
                    }
                    listened to files
                }
                listenedUrls = listenedUrls + flags.first
                downloadedFiles = downloadedFiles.filterKeys { it !in episodeUrls } + flags.second
                feedStates = feedStates + (url to latest.copy(
                    loading = false,
                    feed = feed,
                    error = "",
                    lastRefreshMs = refreshedAt,
                ))
                val shown = minOf(feed.episodes.size, MAX_EPISODES)
                status = "Loaded $shown episode${if (shown == 1) "" else "s"}"
            }
        }
    }

    LaunchedEffect(subscriptionsLoaded, resumeVersion) {
        if (!subscriptionsLoaded) return@LaunchedEffect
        val now = System.currentTimeMillis()
        val due = feedUrls.filter { url ->
            runCatching { PodcastClient.shouldAutoRefresh(context, url, now) }.getOrDefault(false)
        }
        if (due.isNotEmpty()) {
            val firstDue = due.first()
            if (expandedUrl == null) expandedUrl = firstDue
            status = "Refreshing ${due.size} due feed${if (due.size == 1) "" else "s"}…"
            due.forEach { url -> refreshFeed(url, expand = url == firstDue) }
        }
    }

    fun addFeed() {
        if (adding) return
        val candidate = newFeedUrl.trim()
        if (candidate.isEmpty()) {
            error = "Enter a podcast feed URL"
            return
        }
        if (!candidate.startsWith("http://") && !candidate.startsWith("https://")) {
            error = "Feed URL must start with http:// or https://"
            return
        }
        if (candidate in feedUrls) {
            error = "Already subscribed: $candidate"
            return
        }
        val existingUrls = feedUrls
        scope.launch {
            adding = true
            error = ""
            try {
                val added = withContext(Dispatchers.IO) {
                    PodcastStore.addFeedUrl(context, candidate)
                }
                if (added) {
                    val updated = withContext(Dispatchers.IO) {
                        runCatching { PodcastStore.loadFeedUrls(context) }
                            .getOrDefault(existingUrls + candidate)
                    }
                    feedUrls = updated
                    expandedUrl = candidate
                    newFeedUrl = ""
                    status = "Subscribed: $candidate"
                    refreshFeed(candidate, expand = true)
                } else {
                    error = "Could not add feed (already subscribed or 100-feed limit reached)"
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = e.message ?: "Could not add feed"
            } finally {
                adding = false
            }
        }
    }

    fun removeFeed(url: String) {
        val existingUrls = feedUrls
        scope.launch {
            val removed = withContext(Dispatchers.IO) {
                runCatching { PodcastStore.removeFeedUrl(context, url) }.getOrDefault(false)
            }
            if (!removed) {
                error = "Could not remove feed"
                return@launch
            }
            val updated = withContext(Dispatchers.IO) {
                runCatching { PodcastStore.loadFeedUrls(context) }
                    .getOrDefault(existingUrls.filterNot { it == url })
            }
            feedUrls = updated
            feedStates = feedStates - url
            if (expandedUrl == url) expandedUrl = updated.firstOrNull()
            status = "Removed feed"
            error = ""
        }
    }

    fun downloadEpisode(episode: PodcastEpisode) {
        val url = episode.url.trim()
        if (url.isEmpty() || url in downloadingUrls) return
        downloadingUrls = downloadingUrls + url
        error = ""
        scope.launch {
            val file = withContext(Dispatchers.IO) { PodcastClient.downloadEpisode(context, episode) }
            downloadingUrls = downloadingUrls - url
            if (file != null) {
                downloadedFiles = downloadedFiles + (url to file)
                status = "Downloaded ${episode.title.ifBlank { url }}"
            } else {
                error = "Could not download ${episode.title.ifBlank { url }}"
            }
        }
    }

    fun toggleListened(episode: PodcastEpisode) {
        val url = episode.url.trim()
        if (url.isEmpty()) return
        val next = url !in listenedUrls && !PodcastClient.isEpisodeListened(context, url)
        PodcastClient.markEpisodeListened(context, url, next)
        listenedUrls = if (next) listenedUrls + url else listenedUrls - url
        error = ""
        status = if (next) {
            "Marked played: ${episode.title.ifBlank { url }}"
        } else {
            "Marked unplayed: ${episode.title.ifBlank { url }}"
        }
    }

    fun playEpisode(feedTitle: String, episode: PodcastEpisode) {
        if (episode.url.isBlank()) {
            error = "Episode has no audio URL"
            return
        }
        val local = downloadedFiles[episode.url.trim()]?.takeIf { it.isFile }
            ?: PodcastClient.cachedEpisodeFile(context, episode)
        if (!playPodcastEpisode(controller, feedTitle, episode, local)) {
            error = "Player is not connected"
            return
        }
        error = ""
        status = "Playing ${episode.title.ifBlank { episode.url }}"
    }

    val activeState = expandedUrl?.let { feedStates[it] }
    val anyLoading = feedUrls.any { feedStates[it]?.loading == true }
    val panelStatus = when {
        anyLoading -> "LOADING FEEDS…"
        status.isNotBlank() -> status
        else -> ""
    }
    val panelSubtitle = when {
        loadingSubscriptions -> "Loading subscriptions…"
        feedUrls.isEmpty() -> "No subscriptions"
        activeState?.feed != null -> activeState.feed.title.ifBlank { expandedUrl.orEmpty() }
        expandedUrl != null -> expandedUrl.orEmpty()
        else -> "${feedUrls.size} subscription${if (feedUrls.size == 1) "" else "s"}"
    }

    Column(
        modifier = modifier.fillMaxSize().padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        LcdPanel(
            title = "PODCASTS",
            subtitle = panelSubtitle,
            status = panelStatus,
            marquee = activeState?.feed?.title?.length?.let { it > 26 } == true,
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = newFeedUrl,
                onValueChange = {
                    newFeedUrl = it
                    if (error.isNotBlank()) error = ""
                },
                label = { Text("Podcast RSS feed URL") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Add Feed",
                onClick = { addFeed() },
                enabled = !adding,
                icon = Icons.Filled.Add,
            )
        }

        if (error.isNotBlank()) {
            Text(
                text = error,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.error,
            )
        }

        LazyColumn(
            modifier = Modifier.fillMaxWidth().weight(1f),
            contentPadding = PaddingValues(bottom = 8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (loadingSubscriptions) {
                item(key = "loading-subscriptions") {
                    LoadingRow("Loading subscriptions…")
                }
            } else if (feedUrls.isEmpty()) {
                item(key = "empty-subscriptions") {
                    Text(
                        text = "No feeds subscribed yet. Paste an RSS feed URL above and tap Add Feed.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text.copy(alpha = 0.72f),
                    )
                }
            }

            for (url in feedUrls) {
                val feedState = feedStates[url]
                item(key = "feed:$url") {
                    FeedCard(
                        url = url,
                        state = feedState,
                        expanded = expandedUrl == url,
                        onToggle = {
                            expandedUrl = if (expandedUrl == url) null else url
                        },
                        onRefresh = { refreshFeed(url, expand = true) },
                        onRemove = { removeFeed(url) },
                    )
                }

                if (expandedUrl == url) {
                    if (feedState?.loading == true) {
                        item(key = "loading:$url") { LoadingRow("Loading episodes…") }
                    }
                    if (feedState != null && feedState.error.isNotBlank()) {
                        item(key = "error:$url") {
                            FeedErrorRow("Could not load feed: ${feedState.error}")
                        }
                    }
                    val feed = feedState?.feed
                    if (feed != null) {
                        val episodes = feed.episodes.take(MAX_EPISODES)
                        if (feed.episodes.size > MAX_EPISODES) {
                            item(key = "bounded:$url") {
                                Text(
                                    text = "Showing first $MAX_EPISODES of ${feed.episodes.size} episodes",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = colors.text.copy(alpha = 0.68f),
                                )
                            }
                        }
                        if (episodes.isEmpty()) {
                            item(key = "no-episodes:$url") {
                                Text(
                                    text = "No episodes found in this feed.",
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = colors.text.copy(alpha = 0.72f),
                                )
                            }
                        }
                        itemsIndexed(
                            items = episodes,
                            key = { index, _ -> "episode:$url:$index" },
                        ) { _, episode ->
                            val current = isCurrentEpisode(playerState, episode)
                            val episodeUrl = episode.url.trim()
                            EpisodeRow(
                                episode = episode,
                                current = current,
                                playing = current && playerState.isPlaying,
                                listened = episodeUrl in listenedUrls,
                                downloaded = episodeUrl in downloadedFiles,
                                downloading = episodeUrl in downloadingUrls,
                                onPlay = { playEpisode(feed.title, episode) },
                                onDownload = { downloadEpisode(episode) },
                                onToggleListened = { toggleListened(episode) },
                            )
                        }
                    } else if (feedState?.loading != true && feedState?.error.isNullOrBlank()) {
                        item(key = "hint:$url") {
                            Text(
                                text = "Tap Refresh to load episodes.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = colors.text.copy(alpha = 0.72f),
                            )
                        }
                    }
                }
            }
        }
    }
}

private suspend fun fetchAndRecordFeed(
    context: Context,
    url: String,
): Result<Pair<PodcastFeed, Long>> = withContext(Dispatchers.IO) {
    try {
        val feed = PodcastClient.fetchFeed(url)
        val refreshedAt = System.currentTimeMillis()
        PodcastStore.setLastRefresh(context, url, refreshedAt)
        Result.success(feed to refreshedAt)
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Result.failure(e)
    }
}

private fun playPodcastEpisode(
    controller: MediaController?,
    feedTitle: String,
    episode: PodcastEpisode,
    localFile: File? = null,
): Boolean {
    val ctrl = controller ?: return false
    val uri = if (localFile != null && localFile.isFile) {
        Uri.fromFile(localFile).toString()
    } else {
        episode.url
    }
    val item = MediaItem.Builder()
        .setMediaId(episode.url)
        .setUri(uri)
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(episode.title.ifBlank { "Podcast episode" })
                .setArtist(feedTitle.ifBlank { "Podcast" })
                .setAlbumTitle(feedTitle)
                .setDescription(episode.description.ifBlank { null })
                .setMediaType(MediaMetadata.MEDIA_TYPE_PODCAST_EPISODE)
                .setIsPlayable(true)
                .setIsBrowsable(false)
                .build(),
        )
        .build()
    ctrl.setMediaItem(item)
    ctrl.prepare()
    ctrl.play()
    return true
}

private fun Context.findLifecycleOwner(): LifecycleOwner? {
    var current: Context? = this
    while (current != null) {
        if (current is LifecycleOwner) return current
        current = (current as? ContextWrapper)?.baseContext
    }
    return null
}

private fun isCurrentEpisode(state: PlayerSnapshot, episode: PodcastEpisode): Boolean {
    val url = episode.url.trim()
    if (url.isEmpty()) return false
    return state.mediaId == url || state.uri == url
}

@Composable
private fun FeedCard(
    url: String,
    state: FeedUiState?,
    expanded: Boolean,
    onToggle: () -> Unit,
    onRefresh: () -> Unit,
    onRemove: () -> Unit,
) {
    val colors = LocalSkinColors.current
    val shape = RoundedCornerShape(if (colors.squared) 3.dp else 12.dp)
    val details = buildList {
        state?.feed?.let { add("${it.episodes.size} episodes") }
        val refreshedAt = state?.lastRefreshMs ?: 0L
        if (refreshedAt > 0L) add("Updated ${formatTimestamp(refreshedAt)}")
    }.joinToString(" · ")

    Surface(
        color = colors.panel,
        shape = shape,
        border = BorderStroke(
            1.dp,
            if (expanded) colors.accent.copy(alpha = 0.65f) else colors.outline,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().clickable(onClick = onToggle),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = state?.feed?.title?.takeIf { it.isNotBlank() } ?: "Subscribed feed",
                        style = MaterialTheme.typography.titleSmall,
                        color = colors.text,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = url,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text.copy(alpha = 0.68f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (details.isNotBlank()) {
                        Text(
                            text = details,
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.text.copy(alpha = 0.6f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                Icon(
                    imageVector = if (expanded) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                    contentDescription = if (expanded) "Hide episodes" else "Show episodes",
                    tint = colors.text.copy(alpha = 0.75f),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                WinampBevelButton(
                    label = if (state?.loading == true) "Refreshing…" else "Refresh",
                    onClick = onRefresh,
                    enabled = state?.loading != true,
                    icon = Icons.Filled.Refresh,
                    modifier = Modifier.weight(1f),
                )
                WinampBevelButton(
                    label = "Remove",
                    onClick = onRemove,
                    icon = Icons.Filled.Delete,
                )
            }
        }
    }
}

@Composable
private fun EpisodeRow(
    episode: PodcastEpisode,
    current: Boolean,
    playing: Boolean,
    listened: Boolean,
    downloaded: Boolean,
    downloading: Boolean,
    onPlay: () -> Unit,
    onDownload: () -> Unit,
    onToggleListened: () -> Unit,
) {
    val colors = LocalSkinColors.current
    val canPlay = episode.url.isNotBlank()
    val shape = RoundedCornerShape(if (colors.squared) 2.dp else 10.dp)
    val container = when {
        playing -> colors.accent.copy(alpha = if (colors.isDark) 0.22f else 0.16f)
        current -> colors.accent.copy(alpha = if (colors.isDark) 0.12f else 0.09f)
        listened && !colors.squared -> colors.accent.copy(alpha = 0.06f)
        else -> colors.raised
    }
    val borderColor = if (current) colors.accent.copy(alpha = 0.85f) else colors.outline.copy(alpha = 0.8f)
    val meta = buildList {
        if (playing) add("NOW PLAYING") else if (current) add("PAUSED")
        if (listened) add("PLAYED")
        if (downloaded) add("DOWNLOADED")
        val duration = formatDuration(episode.durationMs)
        if (duration.isNotBlank()) add(duration)
        if (episode.published.isNotBlank()) add(episode.published.trim())
    }.joinToString(" · ")

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(container)
            .border(1.dp, borderColor, shape)
            .clickable(enabled = canPlay, onClick = onPlay)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = episode.title.ifBlank { "Untitled episode" },
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.text.copy(alpha = if (listened && !current) 0.72f else 1f),
                    fontWeight = if (current) FontWeight.SemiBold else FontWeight.Normal,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (meta.isNotBlank()) {
                    Text(
                        text = meta,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (current) colors.accent else colors.text.copy(alpha = 0.62f),
                        fontWeight = if (current) FontWeight.SemiBold else FontWeight.Normal,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (episode.description.isNotBlank()) {
                    Text(
                        text = episode.description,
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text.copy(alpha = 0.68f),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            WinampBevelButton(
                label = if (playing) "Playing" else "Play",
                onClick = onPlay,
                enabled = canPlay,
                active = current,
                icon = Icons.Filled.PlayArrow,
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WinampBevelButton(
                label = when {
                    downloading -> "Downloading…"
                    downloaded -> "Downloaded"
                    else -> "Download"
                },
                onClick = onDownload,
                enabled = canPlay && !downloaded && !downloading,
                active = downloaded,
                icon = Icons.Filled.Download,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = if (listened) "Played" else "Mark Played",
                onClick = onToggleListened,
                enabled = canPlay,
                active = listened,
                icon = Icons.Filled.CheckCircle,
                modifier = Modifier.weight(1f),
            )
        }
    }
}

@Composable
private fun LoadingRow(label: String) {
    val colors = LocalSkinColors.current
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        Text(
            text = label,
            style = MaterialTheme.typography.labelMedium,
            color = colors.accent,
        )
    }
}

@Composable
private fun FeedErrorRow(message: String) {
    val colors = LocalSkinColors.current
    Surface(
        color = MaterialTheme.colorScheme.error.copy(alpha = 0.12f),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.error.copy(alpha = 0.55f)),
        shape = RoundedCornerShape(if (colors.squared) 2.dp else 10.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            text = message,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error,
            modifier = Modifier.padding(10.dp),
        )
    }
}

private fun formatDuration(durationMs: Long): String {
    if (durationMs <= 0L) return ""
    val totalSeconds = durationMs / 1000L
    val hours = totalSeconds / 3600L
    val minutes = (totalSeconds % 3600L) / 60L
    val seconds = totalSeconds % 60L
    return if (hours > 0L) {
        String.format(Locale.US, "%d:%02d:%02d", hours, minutes, seconds)
    } else {
        String.format(Locale.US, "%d:%02d", minutes, seconds)
    }
}

private fun formatTimestamp(epochMs: Long): String {
    if (epochMs <= 0L) return ""
    val format = SimpleDateFormat("MMM d, HH:mm", Locale.getDefault())
    return format.format(Date(epochMs))
}
