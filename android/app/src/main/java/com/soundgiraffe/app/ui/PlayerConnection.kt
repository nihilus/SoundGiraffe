package com.soundgiraffe.app.ui

import android.content.ComponentName
import android.os.Bundle
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.MoreExecutors
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.playback.PlaybackService
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

data class PlayerSnapshot(
    val mediaId: String = "",
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val uri: String = "",
    val isPlaying: Boolean = false,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeatMode: Int = Player.REPEAT_MODE_OFF,
    val volume: Float = 1f,
)

/** Connects one MediaController to PlaybackService for the lifetime of the composition. */
@Composable
fun rememberMediaController(): State<MediaController?> {
    val context = LocalContext.current
    val controller = remember { mutableStateOf<MediaController?>(null) }
    DisposableEffect(context) {
        val token = SessionToken(context, ComponentName(context, PlaybackService::class.java))
        val future = MediaController.Builder(context, token).buildAsync()
        future.addListener(
            {
                controller.value = runCatching { future.get() }.getOrNull()
            },
            MoreExecutors.directExecutor(),
        )
        onDispose {
            controller.value = null
            MediaController.releaseFuture(future)
        }
    }
    return controller
}

/** Snapshot of the active player, kept current while playing for seek-bar progress. */
@Composable
fun rememberPlayerState(controller: MediaController?): State<PlayerSnapshot> {
    val state = remember { mutableStateOf(PlayerSnapshot()) }
    DisposableEffect(controller) {
        if (controller == null) {
            state.value = PlayerSnapshot()
            onDispose { }
        } else {
            fun refresh() {
                val item = controller.currentMediaItem
                val meta = item?.mediaMetadata
                state.value = PlayerSnapshot(
                    mediaId = item?.mediaId.orEmpty(),
                    title = meta?.title?.toString().orEmpty(),
                    artist = meta?.artist?.toString().orEmpty(),
                    album = meta?.albumTitle?.toString().orEmpty(),
                    uri = item?.localConfiguration?.uri?.toString().orEmpty(),
                    isPlaying = controller.isPlaying,
                    positionMs = controller.currentPosition.coerceAtLeast(0L),
                    durationMs = controller.duration.takeIf { it != C.TIME_UNSET } ?: 0L,
                    shuffle = controller.shuffleModeEnabled,
                    repeatMode = controller.repeatMode,
                    volume = controller.volume,
                )
            }
            val listener = object : Player.Listener {
                override fun onIsPlayingChanged(isPlaying: Boolean) = refresh()
                override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) = refresh()
                override fun onPlaybackStateChanged(playbackState: Int) = refresh()
                override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) = refresh()
                override fun onRepeatModeChanged(repeatMode: Int) = refresh()
                override fun onVolumeChanged(volume: Float) = refresh()
                override fun onPositionDiscontinuity(
                    oldPosition: Player.PositionInfo,
                    newPosition: Player.PositionInfo,
                    reason: Int,
                ) = refresh()
            }
            controller.addListener(listener)
            refresh()
            onDispose { controller.removeListener(listener) }
        }
    }
    if (state.value.isPlaying) {
        androidx.compose.runtime.LaunchedEffect(controller) {
            while (isActive && controller != null && controller.isPlaying) {
                state.value = state.value.copy(positionMs = controller.currentPosition.coerceAtLeast(0L))
                delay(500L)
            }
        }
    }
    return state
}

private fun trackMediaItem(repository: LibraryRepository, track: Track): MediaItem =
    MediaItem.Builder()
        .setMediaId(track.id)
        .setUri(repository.uriFor(track))
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(track.title)
                .setArtist(track.artist)
                .setAlbumTitle(track.album)
                .setGenre(track.genre)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                .setIsPlayable(true)
                .build(),
        )
        .build()

fun playTrack(controller: MediaController?, repository: LibraryRepository, track: Track) {
    val ctrl = controller ?: return
    ctrl.setMediaItem(trackMediaItem(repository, track))
    ctrl.prepare()
    ctrl.play()
    repository.recordPlay(track.id)
}

fun playTracks(controller: MediaController?, repository: LibraryRepository, tracks: List<Track>) {
    val ctrl = controller ?: return
    if (tracks.isEmpty()) return
    ctrl.setMediaItems(tracks.map { trackMediaItem(repository, it) }, 0, 0L)
    ctrl.prepare()
    ctrl.play()
    tracks.firstOrNull()?.let { repository.recordPlay(it.id) }
}

fun playStation(controller: MediaController?, station: RadioStation) {
    val ctrl = controller ?: return
    val item = MediaItem.Builder()
        .setMediaId(station.id)
        .setUri(station.url)
        .setMediaMetadata(
            MediaMetadata.Builder()
                .setTitle(station.name)
                .setArtist(station.genre.ifBlank { "Web Radio" })
                .setAlbumTitle(station.country)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
                .setIsPlayable(true)
                .build(),
        )
        .build()
    ctrl.setMediaItem(item)
    ctrl.prepare()
    ctrl.play()
}

fun currentQueueIds(controller: MediaController?): List<String> {
    val ctrl = controller ?: return emptyList()
    return (0 until ctrl.mediaItemCount).mapNotNull { index ->
        ctrl.getMediaItemAt(index).mediaId.takeIf { it.isNotBlank() }
    }
}

fun sendCustomCommand(controller: MediaController?, action: String, args: Bundle = Bundle.EMPTY) {
    controller?.sendCustomCommand(SessionCommand(action, Bundle.EMPTY), args)
}
