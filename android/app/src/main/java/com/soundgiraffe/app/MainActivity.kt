package com.soundgiraffe.app

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Equalizer
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.PlayCircle
import androidx.compose.material.icons.filled.Podcasts
import androidx.compose.material.icons.filled.Radio
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Sync
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.Icon
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.soundgiraffe.app.ui.rememberMediaController
import com.soundgiraffe.app.ui.rememberPlayerState
import com.soundgiraffe.app.ui.screens.EqualizerScreen
import com.soundgiraffe.app.ui.screens.LastFmScreen
import com.soundgiraffe.app.ui.screens.LibraryScreen
import com.soundgiraffe.app.ui.screens.MixerConsoleScreen
import com.soundgiraffe.app.ui.screens.NowPlayingScreen
import com.soundgiraffe.app.ui.screens.PodcastScreen
import com.soundgiraffe.app.ui.screens.RadioScreen
import com.soundgiraffe.app.ui.screens.SettingsScreen
import com.soundgiraffe.app.ui.screens.SyncScreen
import com.soundgiraffe.app.ui.theme.LocalSkinColors
import com.soundgiraffe.app.ui.theme.SkinTheme

class MainActivity : ComponentActivity() {
    private val permissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val permissions = requiredPermissions()
        if (permissions.any { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }) {
            permissionLauncher.launch(permissions)
        }
        setContent { SoundGiraffeApp(repository = (application as SoundGiraffeApplication).repository) }
    }

    override fun onPause() {
        super.onPause()
        (application as SoundGiraffeApplication).repository.flush()
    }

    private fun requiredPermissions(): Array<String> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            arrayOf(Manifest.permission.POST_NOTIFICATIONS, Manifest.permission.READ_MEDIA_AUDIO)
        } else {
            arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE)
        }
}

private enum class Destination(val label: String, val shortLabel: String, val icon: ImageVector) {
    LIBRARY("Library", "Library", Icons.Filled.LibraryMusic),
    NOW_PLAYING("Now Playing", "Playing", Icons.Filled.PlayCircle),
    RADIO("Web Radio", "Radio", Icons.Filled.Radio),
    PODCASTS("Podcasts", "Pods", Icons.Filled.Podcasts),
    EQUALIZER("Equalizer", "EQ", Icons.Filled.Equalizer),
    MIXER("Mixer", "Mixer", Icons.Filled.Tune),
    LASTFM("Last.fm", "Last.fm", Icons.Filled.Favorite),
    SYNC("Sync", "Sync", Icons.Filled.Sync),
    SETTINGS("Settings", "Settings", Icons.Filled.Settings),
}

@Composable
private fun SoundGiraffeApp(repository: com.soundgiraffe.app.data.LibraryRepository) {
    var skinMode by remember { mutableStateOf(repository.skinMode()) }
    var customSkin by remember { mutableStateOf(repository.customSkin()) }

    fun onSkinChanged() {
        skinMode = repository.skinMode()
        customSkin = repository.customSkin()
    }

    SkinTheme(mode = skinMode, custom = customSkin) {
        var destination by remember {
            mutableStateOf(
                Destination.values().firstOrNull { it.name == repository.lastDestination() } ?: Destination.LIBRARY,
            )
        }
        val controllerState = rememberMediaController()
        val controller by controllerState
        val playerState by rememberPlayerState(controller)
        val colors = LocalSkinColors.current

        Scaffold(
            containerColor = colors.panel,
            bottomBar = {
                SkinBottomBar(
                    destination = destination,
                    onSelect = { dest ->
                        destination = dest
                        repository.setLastDestination(dest.name)
                    },
                )
            },
        ) { padding ->
            Box(Modifier.fillMaxSize().padding(padding)) {
                when (destination) {
                    Destination.LIBRARY -> LibraryScreen(
                        repository = repository,
                        controller = controller,
                        onOpenNowPlaying = { destination = Destination.NOW_PLAYING },
                    )
                    Destination.NOW_PLAYING -> NowPlayingScreen(
                        state = playerState,
                        controller = controller,
                    )
                    Destination.RADIO -> RadioScreen(
                        repository = repository,
                        controller = controller,
                    )
                    Destination.PODCASTS -> PodcastScreen(
                        repository = repository,
                        controller = controller,
                    )
                    Destination.EQUALIZER -> EqualizerScreen(controller = controller)
                    Destination.MIXER -> MixerConsoleScreen(
                        controller = controller,
                        state = playerState,
                        repository = repository,
                    )
                    Destination.LASTFM -> LastFmScreen(
                        state = playerState,
                        controller = controller,
                    )
                    Destination.SYNC -> SyncScreen(
                        repository = repository,
                        onSkinChanged = { onSkinChanged() },
                    )
                    Destination.SETTINGS -> SettingsScreen(
                        repository = repository,
                        onSkinChanged = { onSkinChanged() },
                    )
                }
            }
        }
    }
}

@Composable
private fun SkinBottomBar(destination: Destination, onSelect: (Destination) -> Unit) {
    val colors = LocalSkinColors.current
    val hardBevel = BorderStroke(
        1.dp,
        Brush.linearGradient(
            listOf(
                colors.bevel_light.copy(alpha = 0.92f),
                colors.bevel_dark.copy(alpha = 0.95f),
            )
        ),
    )
    if (colors.squared) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            color = colors.header,
            shape = RoundedCornerShape(0.dp),
            border = hardBevel,
            shadowElevation = 0.dp,
        ) {
            SkinNavRow(destination, onSelect, Modifier.navigationBarsPadding())
        }
    } else {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 12.dp, vertical = 6.dp),
        ) {
            Surface(
                modifier = Modifier.fillMaxWidth(),
                color = colors.header,
                shape = RoundedCornerShape(24.dp),
                border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.85f)),
                shadowElevation = 8.dp,
            ) {
                SkinNavRow(destination, onSelect)
            }
        }
    }
}

@Composable
private fun SkinNavRow(
    destination: Destination,
    onSelect: (Destination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalSkinColors.current
    Row(
        modifier = modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Destination.values().forEach { dest ->
            val selected = dest == destination
            val itemShape = RoundedCornerShape(if (colors.squared) 2.dp else 16.dp)
            val indicatorShape = RoundedCornerShape(if (colors.squared) 2.dp else 14.dp)
            Column(
                modifier = Modifier
                    .weight(1f)
                    .clip(itemShape)
                    .selectable(
                        selected = selected,
                        onClick = { onSelect(dest) },
                        role = Role.Tab,
                    )
                    .padding(vertical = 3.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Box(
                    modifier = Modifier
                        .clip(indicatorShape)
                        .background(
                            when {
                                !selected -> Color.Transparent
                                colors.squared -> colors.panel
                                else -> colors.accent.copy(alpha = 0.18f)
                            }
                        )
                        .padding(horizontal = if (colors.squared) 12.dp else 11.dp, vertical = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = dest.icon,
                        contentDescription = dest.label,
                        tint = if (selected) colors.accent else colors.text.copy(alpha = 0.58f),
                        modifier = Modifier.size(20.dp),
                    )
                }
                Text(
                    text = dest.shortLabel,
                    color = if (selected) {
                        if (colors.squared) colors.text else colors.accent
                    } else {
                        colors.text.copy(alpha = 0.62f)
                    },
                    fontSize = 10.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    letterSpacing = 0.1.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
