package com.soundgiraffe.app.data

data class Track(
    val id: String,
    val title: String,
    val artist: String,
    val album: String,
    val genre: String,
    val year: Int,
    val durationMs: Long,
    val rating: Int,
    val playCount: Int,
    val uri: String,
    val path: String = "",
)

data class Playlist(
    val id: String,
    val name: String,
    val trackIds: List<String>,
    val auto: Boolean = false,
)

data class RadioStation(
    val id: String,
    val name: String,
    val url: String,
    val genre: String,
    val country: String,
    val bitrate: Int = 0,
)

/** Palette shared with the desktop .sgskin JSON format. */
data class SkinPalette(
    val name: String = "Winamp Classic",
    val author: String = "SoundGiraffe",
    val dark: Boolean = false,
    val chrome: String = "#6E727A",
    val panel: String = "#5A5E66",
    val raised: String = "#8A8F98",
    val lcd_bg: String = "#0A120A",
    val lcd_fg: String = "#5BEB5B",
    val accent: String = "#7AD86E",
    val text: String = "#F2F2EE",
    val bevel_light: String = "#B4BAC2",
    val bevel_dark: String = "#363940",
)

enum class SkinMode {
    MODERN,
    CHROME,
    WINAMP_CLASSIC,
    WINAMP_MIDNIGHT,
    XMMS,
    AUDACITY,
    CUSTOM,
}

data class SyncConfig(
    val host: String = "",
    val port: Int = 4783,
    val token: String = "",
)

data class NowPlayingState(
    val trackId: String = "",
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val playing: Boolean = false,
    val source: String = "",
)

fun formatDuration(ms: Long): String {
    val total = ms / 1000
    val hours = total / 3600
    val minutes = (total % 3600) / 60
    val seconds = total % 60
    return if (hours > 0) "%d:%02d:%02d".format(hours, minutes, seconds)
    else "%d:%02d".format(minutes, seconds)
}
