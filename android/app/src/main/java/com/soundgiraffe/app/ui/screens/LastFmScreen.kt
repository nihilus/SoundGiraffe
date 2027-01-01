package com.soundgiraffe.app.ui.screens

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.Search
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.session.MediaController
import com.soundgiraffe.app.data.LastFmClient
import com.soundgiraffe.app.data.LastFmConfig
import com.soundgiraffe.app.data.LastFmStore
import com.soundgiraffe.app.data.ScrobbleEntry
import com.soundgiraffe.app.ui.PlayerSnapshot
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.IOException

private const val ACTION_NOW_PLAYING = "Now Playing"
private const val ACTION_SCROBBLE = "Scrobble"
private const val ACTION_LOVE = "Love"
private const val ACTION_UNLOVE = "Unlove"
private const val ACTION_SIMILAR = "Find Similar"
private const val ACTION_FLUSH = "Flush Pending"
private const val ACTION_QUEUE = "Queue Scrobble"
private const val ACTION_SAVE = "Save"
private const val ACTION_GET_TOKEN = "Get Auth Token"
private const val ACTION_AUTH_SESSION = "Complete Authorization"
private const val ACTION_MOBILE_SESSION = "Mobile Session Auth"

private val HTML_TAG = Regex("<[^>]*>")
private val WHITESPACE = Regex("\\s+")

private data class LastFmActionResult(
    val status: String,
    val text: String = "",
)

private fun JSONObject.optText(name: String): String {
    val value = opt(name)
    return if (value == null || value === JSONObject.NULL) "" else value.toString().trim()
}

private fun stripMarkup(text: String): String = text
    .replace(HTML_TAG, " ")
    .replace("&amp;", "&")
    .replace("&quot;", "\"")
    .replace("&#39;", "'")
    .replace("&lt;", "<")
    .replace("&gt;", ">")
    .replace(WHITESPACE, " ")
    .trim()

private fun formatTrackInfo(json: JSONObject): String {
    val track = json.optJSONObject("track") ?: return "No track info returned"
    val lines = ArrayList<String>()
    val listeners = track.optText("listeners")
    if (listeners.isNotEmpty()) lines += "Listeners: $listeners"
    val playcount = track.optText("playcount")
    if (playcount.isNotEmpty()) lines += "Playcount: $playcount"
    val userPlaycount = track.optText("userplaycount")
    if (userPlaycount.isNotEmpty()) lines += "Your plays: $userPlaycount"
    val tags = track.optJSONObject("toptags")?.optJSONArray("tag")
    if (tags != null) {
        val names = ArrayList<String>()
        for (i in 0 until tags.length()) {
            val name = tags.optJSONObject(i)?.optText("name").orEmpty()
            if (name.isNotEmpty()) names += name
        }
        if (names.isNotEmpty()) lines += "Tags: ${names.joinToString(", ")}"
    }
    val summary = track.optJSONObject("wiki")?.optText("summary")?.let(::stripMarkup).orEmpty()
    if (summary.isNotEmpty()) lines += summary
    return if (lines.isEmpty()) "No track info available" else lines.joinToString("\n")
}

private fun formatSimilarTracks(json: JSONObject): String {
    val array = json.optJSONObject("similartracks")?.optJSONArray("track")
        ?: return "No similar tracks returned"
    val lines = ArrayList<String>()
    for (i in 0 until array.length()) {
        val item = array.optJSONObject(i) ?: continue
        val name = item.optText("name")
        if (name.isEmpty()) continue
        val artist = when (val raw = item.opt("artist")) {
            is JSONObject -> raw.optText("name")
            is String -> raw.trim()
            else -> ""
        }
        lines += if (artist.isNotEmpty()) "$name — $artist" else name
        if (lines.size >= 10) break
    }
    return if (lines.isEmpty()) "No similar tracks returned" else lines.joinToString("\n")
}

private fun maskSecret(value: String): String = when {
    value.isEmpty() -> ""
    value.length <= 4 -> "••••"
    else -> "••••" + value.takeLast(4)
}

private fun trackDurationSec(state: PlayerSnapshot): Long =
    state.durationMs.coerceAtLeast(0L) / 1000L

private fun trackStartTimestampSec(state: PlayerSnapshot): Long {
    val nowSec = System.currentTimeMillis() / 1000L
    val positionSec = state.positionMs.coerceAtLeast(0L) / 1000L
    return (nowSec - positionSec).coerceAtLeast(0L)
}

@Composable
fun LastFmScreen(
    state: PlayerSnapshot,
    controller: MediaController?,
    modifier: Modifier = Modifier,
    context: Context = LocalContext.current,
) {
    val colors = LocalSkinColors.current
    val scope = rememberCoroutineScope()

    var config by remember { mutableStateOf(LastFmConfig()) }
    var apiKey by remember { mutableStateOf("") }
    var apiSecret by remember { mutableStateOf("") }
    var sessionKey by remember { mutableStateOf("") }
    var username by remember { mutableStateOf("") }
    var enabled by remember { mutableStateOf(false) }
    var authToken by remember { mutableStateOf("") }
    var mobileUsername by remember { mutableStateOf("") }
    var mobilePassword by remember { mutableStateOf("") }

    var pendingCount by remember { mutableStateOf(0) }
    var busyAction by remember { mutableStateOf<String?>(null) }
    var status by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    var resultTitle by remember { mutableStateOf("") }
    var resultText by remember { mutableStateOf("") }
    var loved by remember { mutableStateOf(false) }
    var manualOverride by remember { mutableStateOf(false) }

    val trackKey = remember(state.mediaId, state.artist, state.title) {
        "${state.mediaId}\u0000${state.artist}\u0000${state.title}"
    }
    val latestTrackKey by rememberUpdatedState(trackKey)

    val hasTrack = state.title.isNotBlank() && state.artist.isNotBlank()
    val idle = busyAction == null
    val apiConfigured = config.apiKey.isNotBlank() && config.apiSecret.isNotBlank()
    val sessionConfigured = apiConfigured && config.sessionKey.isNotBlank()
    val trackActionsEnabled = idle && hasTrack && sessionConfigured
    val similarEnabled = idle && hasTrack && config.apiKey.isNotBlank()
    val eligible = LastFmClient.shouldScrobble(state.positionMs, state.durationMs)

    LaunchedEffect(context) {
        val outcome = runCatching {
            withContext(Dispatchers.IO) {
                LastFmStore.load(context) to LastFmStore.pendingScrobbles(context).size
            }
        }
        outcome.fold(
            onSuccess = { (loadedConfig, count) ->
                config = loadedConfig
                apiKey = loadedConfig.apiKey
                apiSecret = loadedConfig.apiSecret
                sessionKey = loadedConfig.sessionKey
                username = loadedConfig.username
                enabled = loadedConfig.enabled
                pendingCount = count
            },
            onFailure = {
                error = "Could not load Last.fm settings."
            },
        )
    }

    LaunchedEffect(trackKey) {
        loved = false
        manualOverride = false
        resultTitle = ""
        resultText = ""
        status = ""
        error = ""
    }

    fun runAction(
        action: String,
        onSuccess: (LastFmActionResult) -> Unit = {},
        block: (LastFmConfig) -> LastFmActionResult,
    ) {
        if (busyAction != null) return
        val activeConfig = config
        busyAction = action
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching { withContext(Dispatchers.IO) { block(activeConfig) } }
            busyAction = null
            val result = outcome.getOrNull()
            if (result != null) {
                val safeStatus = LastFmClient.redact(result.status, activeConfig)
                status = safeStatus
                onSuccess(
                    LastFmActionResult(
                        status = safeStatus,
                        text = LastFmClient.redact(result.text, activeConfig),
                    ),
                )
            } else {
                val raw = outcome.exceptionOrNull()?.message?.takeIf { it.isNotBlank() }
                    ?: "$action failed"
                error = LastFmClient.redact(raw, activeConfig)
            }
        }
    }

    fun sendNowPlaying() {
        if (!hasTrack) return
        val artist = state.artist.trim()
        val title = state.title.trim()
        val album = state.album.trim()
        val durationSec = trackDurationSec(state)
        runAction(ACTION_NOW_PLAYING) { cfg ->
            LastFmClient.updateNowPlaying(artist, title, album, durationSec, cfg)
            LastFmActionResult(status = "Updated Now Playing: $title")
        }
    }

    fun scrobbleNow() {
        if (!hasTrack) return
        val artist = state.artist.trim()
        val title = state.title.trim()
        val album = state.album.trim()
        val durationSec = trackDurationSec(state)
        val timestampSec = trackStartTimestampSec(state)
        runAction(ACTION_SCROBBLE) { cfg ->
            LastFmClient.scrobble(artist, title, album, timestampSec, durationSec, cfg)
            LastFmActionResult(status = "Scrobbled: $title")
        }
    }

    fun toggleLove() {
        if (!hasTrack) return
        val artist = state.artist.trim()
        val title = state.title.trim()
        val wasLoved = loved
        val startedOnTrack = trackKey
        val action = if (wasLoved) ACTION_UNLOVE else ACTION_LOVE
        runAction(
            action = action,
            onSuccess = {
                if (latestTrackKey == startedOnTrack) loved = !wasLoved
            },
        ) { cfg ->
            if (wasLoved) {
                LastFmClient.unloveTrack(artist, title, cfg)
                LastFmActionResult(status = "Unloved: $title")
            } else {
                LastFmClient.loveTrack(artist, title, cfg)
                LastFmActionResult(status = "Loved: $title")
            }
        }
    }

    fun findSimilar() {
        if (!hasTrack) return
        val artist = state.artist.trim()
        val title = state.title.trim()
        runAction(
            action = ACTION_SIMILAR,
            onSuccess = { result ->
                resultTitle = "TRACK INFO / SIMILAR TRACKS"
                resultText = result.text
            },
        ) { cfg ->
            val infoResult = runCatching { LastFmClient.trackInfo(artist, title, cfg.apiKey) }
            val similarResult = runCatching { LastFmClient.similarTracks(artist, title, cfg.apiKey) }
            if (infoResult.isFailure && similarResult.isFailure) {
                throw infoResult.exceptionOrNull()
                    ?: similarResult.exceptionOrNull()
                    ?: IOException("Last.fm request failed")
            }
            val sections = ArrayList<String>()
            val info = infoResult.getOrNull()
            if (info != null) {
                sections += formatTrackInfo(info)
            } else {
                sections += "Track info: ${infoResult.exceptionOrNull()?.message ?: "unavailable"}"
            }
            val similar = similarResult.getOrNull()
            if (similar != null) {
                sections += formatSimilarTracks(similar)
            } else {
                sections += "Similar tracks: ${similarResult.exceptionOrNull()?.message ?: "unavailable"}"
            }
            LastFmActionResult(
                status = "Loaded Last.fm track info",
                text = sections.joinToString("\n\n"),
            )
        }
    }

    fun queueScrobble() {
        if (!hasTrack || busyAction != null) return
        val entry = ScrobbleEntry(
            artist = state.artist.trim(),
            title = state.title.trim(),
            album = state.album.trim(),
            timestampSec = trackStartTimestampSec(state),
            durationSec = trackDurationSec(state),
        )
        val activeConfig = config
        busyAction = ACTION_QUEUE
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) {
                    LastFmStore.queueScrobble(context, entry)
                    LastFmStore.pendingScrobbles(context).size
                }
            }
            busyAction = null
            outcome.fold(
                onSuccess = { count ->
                    pendingCount = count
                    status = LastFmClient.redact(
                        "Queued scrobble: ${entry.title} ($count pending)",
                        activeConfig,
                    )
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(throwable.message ?: "Queue failed", activeConfig)
                },
            )
        }
    }

    fun flushPending() {
        if (busyAction != null) return
        val activeConfig = config
        busyAction = ACTION_FLUSH
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) {
                    val submitted = LastFmStore.flushPending(context, activeConfig)
                    val remaining = LastFmStore.pendingScrobbles(context).size
                    submitted to remaining
                }
            }
            busyAction = null
            outcome.fold(
                onSuccess = { (submitted, remaining) ->
                    pendingCount = remaining
                    status = when {
                        submitted > 0 -> "Flushed $submitted scrobble(s), $remaining still pending"
                        remaining == 0 -> "No pending scrobbles"
                        else -> "Could not flush $remaining pending scrobble(s)"
                    }
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(throwable.message ?: "Flush failed", activeConfig)
                },
            )
        }
    }

    fun currentDraft(): LastFmConfig = LastFmConfig(
        apiKey = apiKey.trim(),
        apiSecret = apiSecret.trim(),
        sessionKey = sessionKey.trim(),
        username = username.trim(),
        enabled = enabled,
    )

    fun saveSettings() {
        if (busyAction != null) return
        val draft = currentDraft()
        busyAction = ACTION_SAVE
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) { LastFmStore.save(context, draft) }
            }
            busyAction = null
            outcome.fold(
                onSuccess = {
                    config = draft
                    status = "Saved Last.fm settings"
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(throwable.message ?: "Save failed", draft)
                },
            )
        }
    }

    fun getAuthToken() {
        if (busyAction != null) return
        val draft = currentDraft()
        if (draft.apiKey.isBlank() || draft.apiSecret.isBlank()) {
            error = "Enter the Last.fm API key and API secret first."
            return
        }
        busyAction = ACTION_GET_TOKEN
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) { LastFmClient.authGetToken(draft) }
            }
            busyAction = null
            outcome.fold(
                onSuccess = { token ->
                    authToken = token
                    status = "Auth token received. Open the auth page, approve access, then tap Complete Authorization."
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(
                        throwable.message ?: "Could not get Last.fm auth token",
                        draft,
                    )
                },
            )
        }
    }

    fun openAuthPage() {
        val token = authToken.trim()
        val draft = currentDraft()
        if (token.isEmpty() || draft.apiKey.isBlank()) {
            error = "Get an auth token first."
            return
        }
        val url = LastFmClient.buildAuthUrl(token, draft.apiKey)
        val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
        if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val opened = try {
            context.startActivity(intent)
            true
        } catch (_: Exception) {
            false
        }
        error = ""
        if (opened) {
            status = "Opened Last.fm authorization page. Approve access, then return and tap Complete Authorization."
        } else {
            val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            clipboard?.setPrimaryClip(ClipData.newPlainText("Last.fm auth link", url))
            status = "No browser available — auth link copied to clipboard."
        }
    }

    fun copyAuthLink() {
        val token = authToken.trim()
        val draft = currentDraft()
        if (token.isEmpty() || draft.apiKey.isBlank()) {
            error = "Get an auth token first."
            return
        }
        val url = LastFmClient.buildAuthUrl(token, draft.apiKey)
        val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        if (clipboard == null) {
            error = "Clipboard is not available."
            return
        }
        clipboard.setPrimaryClip(ClipData.newPlainText("Last.fm auth link", url))
        error = ""
        status = "Copied Last.fm auth link to clipboard."
    }

    fun completeAuthorization() {
        if (busyAction != null) return
        val draft = currentDraft()
        val token = authToken.trim()
        if (draft.apiKey.isBlank() || draft.apiSecret.isBlank()) {
            error = "Enter the Last.fm API key and API secret first."
            return
        }
        if (token.isEmpty()) {
            error = "Get an auth token first."
            return
        }
        busyAction = ACTION_AUTH_SESSION
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) {
                    val response = LastFmClient.authGetSession(token, draft)
                    val session = LastFmClient.extractSession(response)
                        ?: throw IOException("Last.fm did not return a session")
                    val saved = draft.copy(
                        sessionKey = session.key,
                        username = session.username.ifBlank { draft.username },
                        enabled = true,
                    )
                    LastFmStore.save(context, saved)
                    saved
                }
            }
            busyAction = null
            outcome.fold(
                onSuccess = { saved ->
                    config = saved
                    apiKey = saved.apiKey
                    apiSecret = saved.apiSecret
                    sessionKey = saved.sessionKey
                    username = saved.username
                    enabled = saved.enabled
                    authToken = ""
                    status = LastFmClient.redact(
                        "Authorized Last.fm account ${saved.username.ifBlank { "(unknown)" }}",
                        saved,
                    )
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(
                        throwable.message ?: "Authorization failed",
                        draft.apiSecret,
                        draft.sessionKey,
                        token,
                    )
                },
            )
        }
    }

    fun mobileSessionAuth() {
        if (busyAction != null) return
        val draft = currentDraft()
        if (draft.apiKey.isBlank() || draft.apiSecret.isBlank()) {
            error = "Enter the Last.fm API key and API secret first."
            return
        }
        val user = mobileUsername.trim().ifBlank { draft.username.trim() }
        if (user.isEmpty() || mobilePassword.isEmpty()) {
            error = "Enter your Last.fm username and password."
            return
        }
        busyAction = ACTION_MOBILE_SESSION
        status = ""
        error = ""
        scope.launch {
            val outcome = runCatching {
                withContext(Dispatchers.IO) {
                    val response = LastFmClient.authGetMobileSession(user, mobilePassword, draft)
                    val session = LastFmClient.extractSession(response)
                        ?: throw IOException("Last.fm did not return a session")
                    val saved = draft.copy(
                        sessionKey = session.key,
                        username = session.username.ifBlank { user },
                        enabled = true,
                    )
                    LastFmStore.save(context, saved)
                    saved
                }
            }
            busyAction = null
            outcome.fold(
                onSuccess = { saved ->
                    config = saved
                    apiKey = saved.apiKey
                    apiSecret = saved.apiSecret
                    sessionKey = saved.sessionKey
                    username = saved.username
                    enabled = saved.enabled
                    mobilePassword = ""
                    status = LastFmClient.redact(
                        "Authorized Last.fm account ${saved.username.ifBlank { "(unknown)" }}",
                        saved,
                    )
                },
                onFailure = { throwable ->
                    error = LastFmClient.redact(
                        throwable.message ?: "Mobile session authorization failed",
                        draft.apiSecret,
                        draft.sessionKey,
                        mobilePassword,
                        authToken,
                    )
                },
            )
        }
    }

    val cardShape = RoundedCornerShape(if (colors.squared) 3.dp else 18.dp)
    val eligibilityText = when {
        !hasTrack -> "Load a track to update Now Playing or scrobble."
        state.durationMs <= 0L -> "Track duration unknown; enable manual override to scrobble."
        state.durationMs < 30_000L -> "Track is shorter than 30s, so Last.fm will not accept a scrobble."
        eligible -> "Eligible to scrobble now."
        else -> "Not eligible yet: play past half the track or 4:00, or enable manual override."
    }
    val lcdStatus = buildString {
        append(if (enabled) "ENABLED" else "DISABLED")
        append("  ")
        append(
            when {
                !hasTrack -> "NO TRACK"
                eligible -> "SCROBBLE READY"
                state.durationMs in 1L until 30_000L -> "TOO SHORT"
                else -> "NOT YET ELIGIBLE"
            },
        )
        if (pendingCount > 0) append("  PENDING $pendingCount")
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text(
            text = "LAST.FM",
            style = MaterialTheme.typography.titleSmall,
            color = colors.text,
            fontWeight = FontWeight.Bold,
            letterSpacing = 1.8.sp,
        )

        LcdPanel(
            title = state.title.ifBlank { "Nothing playing" },
            subtitle = listOf(state.artist, state.album)
                .filter { it.isNotBlank() }
                .joinToString(" — ")
                .ifBlank { "Last.fm scrobbling" },
            status = lcdStatus,
            marquee = state.title.length > 26,
        )

        if (busyAction != null) {
            Text(
                text = "$busyAction…",
                style = MaterialTheme.typography.labelMedium,
                color = colors.accent,
            )
        }
        if (status.isNotBlank()) {
            Text(
                text = status,
                style = MaterialTheme.typography.labelMedium,
                color = colors.accent,
            )
        }
        if (error.isNotBlank()) {
            Text(
                text = error,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.error,
            )
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.raised,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = "CURRENT TRACK",
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.text,
                    letterSpacing = 1.4.sp,
                )
                Text(
                    text = eligibilityText,
                    style = MaterialTheme.typography.bodySmall,
                    color = if (eligible) colors.accent else colors.text.copy(alpha = 0.72f),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinampBevelButton(
                        label = if (busyAction == ACTION_NOW_PLAYING) "Sending…" else "Now Playing",
                        onClick = { sendNowPlaying() },
                        enabled = trackActionsEnabled,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = if (busyAction == ACTION_SCROBBLE) "Scrobbling…" else "Scrobble",
                        onClick = { scrobbleNow() },
                        enabled = trackActionsEnabled && (eligible || manualOverride),
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinampBevelButton(
                        label = when (busyAction) {
                            ACTION_LOVE, ACTION_UNLOVE -> if (loved) "Unloving…" else "Loving…"
                            else -> if (loved) "Unlove" else "Love"
                        },
                        onClick = { toggleLove() },
                        enabled = trackActionsEnabled,
                        active = loved,
                        icon = if (loved) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = if (busyAction == ACTION_SIMILAR) "Loading…" else "Find Similar",
                        onClick = { findSimilar() },
                        enabled = similarEnabled,
                        icon = Icons.Filled.Search,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Manual scrobble override",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text.copy(alpha = 0.8f),
                        modifier = Modifier.weight(1f),
                    )
                    Switch(
                        checked = manualOverride,
                        onCheckedChange = { manualOverride = it },
                        enabled = hasTrack,
                    )
                }
            }
        }

        if (resultText.isNotBlank()) {
            Surface(
                modifier = Modifier.fillMaxWidth(),
                shape = cardShape,
                color = colors.panel,
                border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = resultTitle.ifBlank { "LAST.FM RESULT" },
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.text,
                        letterSpacing = 1.2.sp,
                    )
                    Text(
                        text = resultText,
                        style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                        color = colors.text.copy(alpha = 0.9f),
                    )
                }
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.raised,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "SCROBBLE QUEUE",
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.text,
                        letterSpacing = 1.4.sp,
                    )
                    Text(
                        text = "$pendingCount pending",
                        style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                        color = if (pendingCount > 0) colors.gold else colors.text.copy(alpha = 0.65f),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinampBevelButton(
                        label = if (busyAction == ACTION_FLUSH) "Flushing…" else "Flush Pending",
                        onClick = { flushPending() },
                        enabled = idle && sessionConfigured,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = if (busyAction == ACTION_QUEUE) "Queueing…" else "Queue Scrobble",
                        onClick = { queueScrobble() },
                        enabled = idle && hasTrack,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }

        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = cardShape,
            color = colors.raised,
            border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.75f)),
            shadowElevation = if (colors.squared) 0.dp else 1.dp,
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = "LAST.FM ACCOUNT",
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.text,
                    letterSpacing = 1.4.sp,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "Enable scrobbling",
                        style = MaterialTheme.typography.bodyMedium,
                        color = colors.text,
                        modifier = Modifier.weight(1f),
                    )
                    Switch(
                        checked = enabled,
                        onCheckedChange = { enabled = it },
                    )
                }
                OutlinedTextField(
                    value = apiKey,
                    onValueChange = { apiKey = it },
                    label = { Text("API key") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = apiSecret,
                    onValueChange = { apiSecret = it },
                    label = { Text("API secret") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = sessionKey,
                    onValueChange = { sessionKey = it },
                    label = { Text("Session key") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = username,
                    onValueChange = { username = it },
                    label = { Text("Username") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (sessionKey.isNotBlank()) {
                    Text(
                        text = "Saved session: ${maskSecret(sessionKey)}" +
                            if (username.isNotBlank()) " · $username" else "",
                        style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                        color = colors.accent,
                    )
                }
                Text(
                    text = "AUTHENTICATION",
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.text.copy(alpha = 0.85f),
                    letterSpacing = 1.2.sp,
                )
                WinampBevelButton(
                    label = if (busyAction == ACTION_GET_TOKEN) "Getting token…" else "Get Auth Token",
                    onClick = { getAuthToken() },
                    enabled = idle && apiKey.isNotBlank() && apiSecret.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = authToken,
                    onValueChange = { authToken = it },
                    label = { Text("Auth token") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    WinampBevelButton(
                        label = "Open Auth Page",
                        onClick = { openAuthPage() },
                        enabled = idle && authToken.isNotBlank() && apiKey.isNotBlank(),
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Copy Link",
                        onClick = { copyAuthLink() },
                        enabled = idle && authToken.isNotBlank() && apiKey.isNotBlank(),
                        modifier = Modifier.weight(1f),
                    )
                }
                WinampBevelButton(
                    label = if (busyAction == ACTION_AUTH_SESSION) "Completing…" else "Complete Authorization",
                    onClick = { completeAuthorization() },
                    enabled = idle && authToken.isNotBlank() &&
                        apiKey.isNotBlank() && apiSecret.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    text = "Mobile session auth (no browser)",
                    style = MaterialTheme.typography.labelMedium,
                    color = colors.text.copy(alpha = 0.75f),
                )
                OutlinedTextField(
                    value = mobileUsername,
                    onValueChange = { mobileUsername = it },
                    label = { Text("Last.fm username") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = mobilePassword,
                    onValueChange = { mobilePassword = it },
                    label = { Text("Last.fm password") },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                WinampBevelButton(
                    label = if (busyAction == ACTION_MOBILE_SESSION) "Authorizing…" else "Authorize Mobile Session",
                    onClick = { mobileSessionAuth() },
                    enabled = idle && apiKey.isNotBlank() && apiSecret.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (!sessionConfigured) {
                    Text(
                        text = "Enter and save the API key, API secret and session key to enable scrobbling actions.",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.text.copy(alpha = 0.7f),
                    )
                }
                WinampBevelButton(
                    label = if (busyAction == ACTION_SAVE) "Saving…" else "Save Settings",
                    onClick = { saveSettings() },
                    enabled = idle,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}
