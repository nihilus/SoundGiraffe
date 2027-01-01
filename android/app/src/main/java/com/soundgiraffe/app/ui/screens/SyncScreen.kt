package com.soundgiraffe.app.ui.screens

import android.Manifest
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothServerSocket
import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.MediaStore
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.soundgiraffe.app.R
import com.soundgiraffe.app.data.DiscoveredDesktop
import com.soundgiraffe.app.data.LibraryRepository
import com.soundgiraffe.app.data.NowPlayingState
import com.soundgiraffe.app.data.Playlist
import com.soundgiraffe.app.data.RadioStation
import com.soundgiraffe.app.data.SgplCodec
import com.soundgiraffe.app.data.SgplEntry
import com.soundgiraffe.app.data.SgplMixing
import com.soundgiraffe.app.data.SgplPlaylist
import com.soundgiraffe.app.data.SkinPalette
import com.soundgiraffe.app.data.BluetoothPeerSync
import com.soundgiraffe.app.data.BluetoothSync
import com.soundgiraffe.app.data.BundleResult
import com.soundgiraffe.app.data.PeerInfo
import com.soundgiraffe.app.data.PeerSyncSummary
import com.soundgiraffe.app.data.PeerWifiSync
import com.soundgiraffe.app.data.SyncSummary
import com.soundgiraffe.app.data.SyncClient
import com.soundgiraffe.app.data.SyncConfig
import com.soundgiraffe.app.data.SyncPayload
import com.soundgiraffe.app.data.Track
import com.soundgiraffe.app.data.UsbSyncManager
import com.soundgiraffe.app.data.discoverDesktop
import com.soundgiraffe.app.ui.rememberMediaController
import com.soundgiraffe.app.ui.rememberPlayerState
import com.soundgiraffe.app.ui.theme.LcdPanel
import com.soundgiraffe.app.ui.theme.WinampBevelButton
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.ServerSocket
import java.security.SecureRandom
import java.util.UUID

private const val PREFS_NAME = "soundgiraffe"
private const val KEY_DEVICE_ID = "sync_device_id"
private const val KEY_LIBRARY_REVISION = "sync_library_revision"
private const val KEY_PLAYLIST_REVISION = "sync_playlist_revision"
private const val KEY_SYNCED_PLAYLIST_IDS = "sync_playlist_ids"
private const val KEY_SYNCED_MTIME_PREFIX = "sync_file_mtime:"
private const val KEY_UPLOADED_FILES = "sync_uploaded_files"
private const val KEY_PUSHED_PLAYS_PREFIX = "sync_pushed_plays:"
private const val KEY_PEER_PAIRING_CODE = "peer_pairing_code"
private const val DISCOVERY_TIMEOUT_MS = 1500
private const val MAX_PARALLEL_DOWNLOADS = 4
private val AUDIO_EXTENSIONS = setOf("mp3", "wav", "m4a", "ogg", "flac", "aac", "opus", "3gp", "webm", "aiff")

@Composable
fun SyncScreen(
    repository: LibraryRepository,
    onSkinChanged: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val syncController = rememberMediaController().value
    val playerState by rememberPlayerState(syncController)
    val initial = remember { repository.syncConfig() }
    var host by remember { mutableStateOf(initial.host) }
    var port by remember { mutableStateOf(initial.port.toString()) }
    var token by remember { mutableStateOf(initial.token) }
    val syncConfigured = host.isNotBlank() && token.isNotBlank()
    val notConnected = stringResource(R.string.sync_status)
    val loadingText = stringResource(R.string.loading)
    var status by remember { mutableStateOf(notConnected) }
    var error by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf("") }
    var discovered by remember { mutableStateOf<List<DiscoveredDesktop>>(emptyList()) }
    var discovering by remember { mutableStateOf(false) }
    var discoveryMessage by remember { mutableStateOf("") }
    var usbRoot by remember {
        mutableStateOf(Environment.getExternalStorageDirectory().absolutePath)
    }
    var fallbackBusy by remember { mutableStateOf(false) }
    var fallbackStatus by remember { mutableStateOf("") }
    var fallbackError by remember { mutableStateOf("") }
    var pendingUsbAction by remember { mutableStateOf<String?>(null) }
    var btServer by remember { mutableStateOf<BluetoothServerSocket?>(null) }
    var btHosting by remember { mutableStateOf(false) }
    var btBusy by remember { mutableStateOf(false) }
    var btStatus by remember { mutableStateOf("") }
    var btProgress by remember { mutableStateOf("") }
    var btError by remember { mutableStateOf("") }
    var btSummary by remember { mutableStateOf("") }
    var btPairedDevices by remember { mutableStateOf<List<BluetoothDevice>>(emptyList()) }
    var btShowDevices by remember { mutableStateOf(false) }
    var btPermissionGrantedAction by remember { mutableStateOf<(() -> Unit)?>(null) }
    var peerTransport by remember { mutableStateOf(PeerTransport.WIFI) }
    var peerCode by remember { mutableStateOf(loadOrCreatePeerCode(context)) }
    var wifiPeerServer by remember { mutableStateOf<ServerSocket?>(null) }
    var wifiPeerHosting by remember { mutableStateOf(false) }
    var wifiPeerBusy by remember { mutableStateOf(false) }
    var wifiPeerStatus by remember { mutableStateOf("") }
    var wifiPeerError by remember { mutableStateOf("") }
    var wifiPeers by remember { mutableStateOf<List<PeerInfo>>(emptyList()) }
    var wifiPeersSearched by remember { mutableStateOf(false) }

    DisposableEffect(Unit) {
        onDispose {
            try {
                btServer?.close()
            } catch (_: IOException) {
            } catch (_: SecurityException) {
            }
            btServer = null
            try {
                wifiPeerServer?.close()
            } catch (_: IOException) {
            } catch (_: SecurityException) {
            }
            wifiPeerServer = null
        }
    }

    val requestBluetoothConnect = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        val action = btPermissionGrantedAction
        btPermissionGrantedAction = null
        if (granted) {
            btError = ""
            action?.invoke()
        } else {
            btError = "Nearby devices (BLUETOOTH_CONNECT) permission is required for " +
                "phone-to-phone Bluetooth sync. Grant it in Android Settings."
        }
    }

    fun currentConfig(): SyncConfig = SyncConfig(
        host = host.trim(),
        port = port.trim().toIntOrNull() ?: 4783,
        token = token.trim(),
    )

    fun selectDesktop(desktop: DiscoveredDesktop) {
        host = desktop.host
        port = desktop.port.toString()
        repository.saveSyncConfig(currentConfig())
        discoveryMessage = "Using ${desktop.device} at ${desktop.host}:${desktop.port}"
        error = ""
    }

    fun findDesktop() {
        scope.launch {
            discovering = true
            error = ""
            discoveryMessage = ""
            val found = withContext(Dispatchers.IO) {
                discoverDesktop(DISCOVERY_TIMEOUT_MS, host.trim().takeIf { it.isNotEmpty() })
            }
            discovered = found
            discovering = false
            if (found.isEmpty()) {
                discoveryMessage = "No desktop answered on Wi-Fi/LAN (UDP 4784). " +
                    "Enter the desktop IP and token manually."
                status = notConnected
            } else {
                selectDesktop(found.first())
                status = "Wi-Fi/LAN desktop: ${found.first().device}"
            }
        }
    }

    fun runSyncAction(block: suspend (SyncClient) -> String) {
        val config = currentConfig()
        if (config.host.isBlank()) {
            error = "Enter the desktop host IP first."
            return
        }
        repository.saveSyncConfig(config)
        scope.launch {
            busy = true
            error = ""
            progress = ""
            status = loadingText
            try {
                val result = withContext(Dispatchers.IO) { block(SyncClient(config)) }
                status = result
            } catch (e: Exception) {
                error = e.message ?: "Sync failed"
                status = notConnected
            } finally {
                busy = false
            }
        }
    }

    fun runUsbBundle(action: String, root: File) {
        scope.launch {
            fallbackBusy = true
            fallbackStatus = if (action == "export") "Exporting USB bundle to ${root.absolutePath}…"
            else "Importing USB bundle from ${root.absolutePath}…"
            fallbackError = ""
            try {
                val result = withContext(Dispatchers.IO) {
                    if (action == "export") {
                        UsbSyncManager.exportBundle(context, root, repository)
                    } else {
                        UsbSyncManager.importBundle(context, root, repository)
                    }
                }
                fallbackStatus = formatBundleResult(action, root, result)
                if (result.errors.isNotEmpty()) {
                    fallbackError = result.errors.take(3).joinToString(" | ") { it.take(120) } +
                        if (result.errors.size > 3) " (+${result.errors.size - 3} more)" else ""
                }
            } catch (e: Exception) {
                fallbackStatus = "USB bundle failed"
                fallbackError = e.message ?: "USB bundle failed"
            } finally {
                fallbackBusy = false
            }
        }
    }

    val pickUsbRoot = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        val action = pendingUsbAction
        pendingUsbAction = null
        if (uri == null) {
            if (action != null) fallbackStatus = "USB folder selection cancelled."
            return@rememberLauncherForActivityResult
        }
        val root = resolveDocumentTreeFile(uri)
        if (root == null) {
            fallbackStatus = ""
            fallbackError = "That folder cannot be used as a local path. " +
                "Pick a folder on internal storage or type a path like /sdcard/Download."
        } else {
            usbRoot = root.absolutePath
            if (action != null) runUsbBundle(action, root)
        }
    }

    fun requestUsbBundle(action: String) {
        val typed = usbRoot.trim()
        val root = File(typed).takeIf { typed.isNotEmpty() && it.isDirectory }
        if (root != null) {
            runUsbBundle(action, root)
        } else {
            pendingUsbAction = action
            pickUsbRoot.launch(null)
        }
    }

    fun savePeerCode(value: String) {
        peerCode = value
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_PEER_PAIRING_CODE, value.trim())
            .apply()
    }

    fun stopWifiPeerHosting() {
        try {
            wifiPeerServer?.close()
        } catch (_: IOException) {
        } catch (_: SecurityException) {
        }
        wifiPeerServer = null
        wifiPeerHosting = false
        wifiPeerStatus = "Peer Wi-Fi/LAN hosting stopped"
        wifiPeerError = ""
    }

    fun startWifiPeerHosting() {
        if (wifiPeerHosting) return
        val code = peerCode.trim()
        if (code.isBlank()) {
            wifiPeerError = "Enter a pairing code first."
            return
        }
        wifiPeerError = ""
        wifiPeerStatus = "Starting peer Wi-Fi/LAN host with pairing token $code…"
        scope.launch(Dispatchers.IO) {
            val onStatus: (String) -> Unit = { text ->
                scope.launch(Dispatchers.Main.immediate) { wifiPeerStatus = "$text (token: $code)" }
            }
            val server = try {
                PeerWifiSync.startServer(repository, code, onStatus)
            } catch (e: Exception) {
                withContext(Dispatchers.Main.immediate) {
                    wifiPeerHosting = false
                    wifiPeerStatus = "Could not start peer Wi-Fi/LAN host"
                    wifiPeerError = e.message ?: "Peer server failed"
                }
                return@launch
            }
            withContext(Dispatchers.Main.immediate) {
                wifiPeerServer = server
                wifiPeerHosting = !server.isClosed
                wifiPeerStatus = "Hosting peer sync on Wi-Fi/LAN — pairing token: $code"
            }
        }
    }

    fun findWifiPeers() {
        wifiPeerBusy = true
        wifiPeerError = ""
        wifiPeerStatus = "Searching for phones on Wi-Fi/LAN…"
        scope.launch(Dispatchers.IO) {
            val found = PeerWifiSync.discoverPeers(DISCOVERY_TIMEOUT_MS)
            withContext(Dispatchers.Main.immediate) {
                wifiPeerBusy = false
                wifiPeers = found
                wifiPeersSearched = true
                wifiPeerStatus = if (found.isEmpty()) {
                    "No peer phones answered on Wi-Fi/LAN."
                } else {
                    "Found ${found.size} peer phone(s) — tap one to sync"
                }
            }
        }
    }

    fun syncWithPeer(peer: PeerInfo) {
        wifiPeerBusy = true
        wifiPeerError = ""
        val label = "${peer.device} — ${peer.host}:${peer.port}"
        wifiPeerStatus = "Syncing with $label over Wi-Fi/LAN…"
        scope.launch(Dispatchers.IO) {
            val onStatus: (String) -> Unit = { text ->
                scope.launch(Dispatchers.Main.immediate) { wifiPeerStatus = text }
            }
            val result = PeerWifiSync.syncWithPeer(
                host = peer.host,
                port = peer.port,
                token = peerCode.trim(),
                repository = repository,
                onStatus = onStatus,
            )
            withContext(Dispatchers.Main.immediate) {
                wifiPeerBusy = false
                val failure = result.exceptionOrNull()
                if (failure != null) {
                    wifiPeerStatus = "Peer sync with $label failed"
                    wifiPeerError = failure.message ?: "Could not sync with $label"
                } else {
                    val summary = result.getOrThrow()
                    wifiPeerStatus = summary.format()
                    if (summary.errors.isNotEmpty()) {
                        wifiPeerError = summary.errors.take(3).joinToString(" | ") { it.take(160) } +
                            if (summary.errors.size > 3) " (+${summary.errors.size - 3} more)" else ""
                    } else {
                        onSkinChanged()
                    }
                }
            }
        }
    }

    fun ensureBluetoothConnectPermission(onGranted: () -> Unit): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            btPermissionGrantedAction = onGranted
            requestBluetoothConnect.launch(Manifest.permission.BLUETOOTH_CONNECT)
            return false
        }
        return true
    }

    fun stopBluetoothHosting() {
        try {
            btServer?.close()
        } catch (_: IOException) {
        } catch (_: SecurityException) {
        }
        btServer = null
        btHosting = false
        btProgress = ""
        btStatus = "Bluetooth hosting stopped"
    }

    fun startBluetoothHosting() {
        if (!ensureBluetoothConnectPermission { startBluetoothHosting() }) return
        if (btHosting) return
        btError = ""
        btSummary = ""
        if (!BluetoothSync.isAvailable()) {
            btStatus = "Bluetooth is not available"
            btError = "Turn on Bluetooth and grant Nearby devices (BLUETOOTH_CONNECT) permission."
            return
        }
        btStatus = "Starting Bluetooth host…"
        btProgress = "Waiting for a paired phone…"
        scope.launch(Dispatchers.IO) {
            val onStatus: (String) -> Unit = { text ->
                scope.launch(Dispatchers.Main.immediate) { btProgress = text }
            }
            val server = try {
                BluetoothPeerSync.hostSession(repository, onStatus)
            } catch (e: Exception) {
                withContext(Dispatchers.Main.immediate) {
                    btStatus = "Could not start Bluetooth host"
                    btError = e.message ?: "Bluetooth SPP server failed"
                    btProgress = ""
                }
                return@launch
            }
            withContext(Dispatchers.Main.immediate) {
                btServer = server
                btHosting = server != null
                if (server == null) {
                    btStatus = "Could not start Bluetooth host"
                    btError = "Turn on Bluetooth, grant Nearby devices (BLUETOOTH_CONNECT), " +
                        "and make this phone discoverable to the paired phone."
                    btProgress = ""
                } else {
                    btStatus = "Hosting Bluetooth peer sync (phone-to-phone offline)"
                    btProgress = "Waiting for a paired phone to connect…"
                }
            }
        }
    }

    fun loadPairedPhones() {
        if (!ensureBluetoothConnectPermission { loadPairedPhones() }) return
        val adapter = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothAdapter
            ?: BluetoothAdapter.getDefaultAdapter()
        if (adapter == null) {
            btStatus = "Bluetooth is not available"
            btError = "This device has no Bluetooth adapter."
            btPairedDevices = emptyList()
            btShowDevices = false
            return
        }
        val devices = try {
            adapter.bondedDevices.toList()
        } catch (e: SecurityException) {
            btStatus = "Bluetooth permission denied"
            btError = e.message ?: "Grant Nearby devices (BLUETOOTH_CONNECT) permission."
            return
        }
        btPairedDevices = devices
        btShowDevices = devices.isNotEmpty()
        btError = ""
        btStatus = if (devices.isEmpty()) {
            "No paired Bluetooth devices"
        } else {
            "Paired Bluetooth devices (${devices.size}) — tap a phone to sync"
        }
        if (devices.isEmpty()) {
            btError = "Pair the other phone in Android Settings → Bluetooth first."
        }
    }

    fun syncWithPairedPhone(device: BluetoothDevice) {
        if (!ensureBluetoothConnectPermission { syncWithPairedPhone(device) }) return
        if (!BluetoothSync.isAvailable()) {
            btStatus = "Bluetooth is not available"
            btError = "Turn on Bluetooth and grant Nearby devices (BLUETOOTH_CONNECT) permission."
            return
        }
        val label = try {
            device.name ?: device.address
        } catch (_: SecurityException) {
            device.address
        }
        btBusy = true
        btError = ""
        btSummary = ""
        btStatus = "Syncing with $label over Bluetooth…"
        btProgress = "Connecting over Bluetooth SPP…"
        scope.launch(Dispatchers.IO) {
            try {
                val onStatus: (String) -> Unit = { text ->
                    scope.launch(Dispatchers.Main.immediate) { btProgress = text }
                }
                val result = BluetoothPeerSync.connectAndSync(device.address, repository, onStatus)
                withContext(Dispatchers.Main.immediate) {
                    val failure = result.exceptionOrNull()
                    if (failure != null) {
                        btStatus = "Bluetooth peer sync with $label failed"
                        btError = failure.message ?: "Could not sync with $label"
                    } else {
                        val summary = result.getOrThrow()
                        btSummary = summary.format()
                        if (summary.errors.isEmpty()) {
                            onSkinChanged()
                            btStatus = "Bluetooth peer sync with ${summary.peerDevice.ifBlank { label }} complete"
                        } else {
                            btStatus = "Bluetooth peer sync finished with errors"
                            btError = summary.errors.take(3).joinToString(" | ") { it.take(160) } +
                                if (summary.errors.size > 3) " (+${summary.errors.size - 3} more)" else ""
                        }
                    }
                    btProgress = ""
                }
            } catch (e: SecurityException) {
                withContext(Dispatchers.Main.immediate) {
                    btStatus = "Bluetooth permission denied"
                    btError = e.message ?: "Grant Nearby devices (BLUETOOTH_CONNECT) permission."
                    btProgress = ""
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main.immediate) {
                    btStatus = "Bluetooth peer sync failed"
                    btError = e.message ?: "Could not sync with $label"
                    btProgress = ""
                }
            } finally {
                withContext(Dispatchers.Main.immediate) { btBusy = false }
            }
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
            title = "DESKTOP SYNC",
            subtitle = if (host.isBlank()) "Not configured" else "${currentConfig().host}:${currentConfig().port}",
            status = status,
        )

        Text("1. Wi-Fi / LAN — primary transport", style = MaterialTheme.typography.titleMedium)
        Text(
            text = "Keep the desktop and phone on the same network. Discovery, Ping, Sync " +
                "and Full Sync all use Wi-Fi/LAN; USB bundles and phone-to-phone Bluetooth " +
                "are offline options below.",
            style = MaterialTheme.typography.bodySmall,
        )
        WinampBevelButton(
            label = if (discovering) "Searching Wi-Fi…" else "Find Desktop on Wi-Fi",
            onClick = { findDesktop() },
            enabled = !busy && !discovering,
            modifier = Modifier.fillMaxWidth(),
        )
        if (discoveryMessage.isNotBlank()) {
            Text(text = discoveryMessage, style = MaterialTheme.typography.bodySmall)
        }
        if (discovered.isNotEmpty()) {
            Text("Detected desktops (tap to use)", style = MaterialTheme.typography.titleSmall)
            discovered.forEach { desktop ->
                WinampBevelButton(
                    label = "${desktop.device} — ${desktop.host}:${desktop.port}",
                    onClick = { selectDesktop(desktop) },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }

        OutlinedTextField(
            value = host,
            onValueChange = { host = it },
            label = { Text(stringResource(R.string.sync_host)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = port,
            onValueChange = { port = it },
            label = { Text(stringResource(R.string.sync_port)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = token,
            onValueChange = { token = it },
            label = { Text(stringResource(R.string.sync_token)) },
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
        )

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WinampBevelButton(
                label = "Save config",
                onClick = {
                    repository.saveSyncConfig(currentConfig())
                    status = "Configuration saved"
                    error = ""
                },
            )
            WinampBevelButton(
                label = "Ping (Wi-Fi)",
                onClick = {
                    runSyncAction { client ->
                        val pong = client.ping()
                        "Wi-Fi/LAN ping ok (${pong.optString("status", "ok")})"
                    }
                },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
        }
        WinampBevelButton(
            label = stringResource(R.string.sync_connect),
            onClick = {
                runSyncAction { client ->
                    val pong = client.ping()
                    val payload = client.fetchLibrary()
                    repository.applySyncPayload(payload)
                    onSkinChanged()
                    "Connected over Wi-Fi (${pong.optString("status", "ok")}): " +
                        "${payload.tracks.size} tracks, ${payload.playlists.size} playlists, " +
                        "${payload.radio.size} stations"
                }
            },
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        )

        Text("Push to desktop (Wi-Fi)", style = MaterialTheme.typography.titleSmall)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            WinampBevelButton(
                label = "Ratings",
                onClick = {
                    runSyncAction { client ->
                        val rated = repository.loadLocalTracks().filter { it.rating > 0 }
                        rated.forEach { client.pushRating(it.id, it.rating) }
                        "Pushed ${rated.size} ratings"
                    }
                },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Playlists",
                onClick = {
                    runSyncAction { client ->
                        val lists = repository.playlists()
                        lists.forEach { client.pushPlaylist(it.name, it.trackIds) }
                        "Pushed ${lists.size} playlists"
                    }
                },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Stations",
                onClick = {
                    runSyncAction { client ->
                        val stations = repository.radioStations()
                        stations.forEach { client.pushStation(it) }
                        "Pushed ${stations.size} stations"
                    }
                },
                enabled = !busy,
                modifier = Modifier.weight(1f),
            )
        }
        WinampBevelButton(
            label = if (busy) "Syncing…" else "Push all",
            onClick = {
                runSyncAction { client ->
                    val rated = repository.loadLocalTracks().filter { it.rating > 0 }
                    val lists = repository.playlists()
                    val stations = repository.radioStations()
                    rated.forEach { client.pushRating(it.id, it.rating) }
                    lists.forEach { client.pushPlaylist(it.name, it.trackIds) }
                    stations.forEach { client.pushStation(it) }
                    "Pushed ${rated.size} ratings, ${lists.size} playlists, ${stations.size} stations"
                }
            },
            enabled = !busy,
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            WinampBevelButton(
                label = "Push Now Playing",
                onClick = {
                    val snapshot = playerState
                    if (!syncConfigured) {
                        error = "Enter the desktop host and sync token first."
                    } else if (snapshot.mediaId.isBlank() &&
                        snapshot.title.isBlank() &&
                        snapshot.uri.isBlank()
                    ) {
                        error = "Nothing is loaded in the player to push."
                    } else {
                        runSyncAction { client ->
                            client.pushCurrentNowPlaying(snapshot)
                            "Pushed Now Playing: ${snapshot.title.ifBlank { snapshot.mediaId }}"
                        }
                    }
                },
                enabled = !busy && syncConfigured,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "Push Play Counts",
                onClick = {
                    if (!syncConfigured) {
                        error = "Enter the desktop host and sync token first."
                    } else {
                        runSyncAction { client ->
                            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                            val tracks = repository.loadLocalTracks()
                            val updates = LinkedHashMap<String, Int>()
                            var pushedTracks = 0
                            var pushedPlays = 0
                            for (track in tracks) {
                                if (track.playCount <= 0) continue
                                val alreadyPushed = prefs.getInt(KEY_PUSHED_PLAYS_PREFIX + track.id, 0)
                                val delta = track.playCount - alreadyPushed
                                if (delta <= 0) continue
                                client.pushPlayCount(track.id, delta)
                                updates[track.id] = track.playCount
                                pushedTracks++
                                pushedPlays += delta
                            }
                            if (updates.isNotEmpty()) {
                                val editor = prefs.edit()
                                updates.forEach { (id, count) ->
                                    editor.putInt(KEY_PUSHED_PLAYS_PREFIX + id, count)
                                }
                                editor.apply()
                            }
                            if (pushedTracks == 0) {
                                "No new local play counts to push"
                            } else {
                                "Pushed $pushedPlays play(s) for $pushedTracks track(s)"
                            }
                        }
                    }
                },
                enabled = !busy && syncConfigured,
                modifier = Modifier.weight(1f),
            )
        }

        Text("Two-way sync (Wi-Fi)", style = MaterialTheme.typography.titleSmall)
        WinampBevelButton(
            label = "Full Sync over Wi-Fi (playlists + files + metadata)",
            onClick = {
                runSyncAction { client ->
                    val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                    val result = performFullSync(
                        client = client,
                        context = context,
                        repository = repository,
                        prefs = prefs,
                        onProgress = { text -> progress = text },
                    )
                    withContext(Dispatchers.Main.immediate) {
                        onSkinChanged()
                        if (result.errors.isNotEmpty()) {
                            error = result.errors.joinToString(" | ") { it.take(160) }
                        }
                    }
                    result.toStatus()
                }
            },
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        )

        if (busy) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
        }
        if (progress.isNotBlank()) {
            Text(text = progress, style = MaterialTheme.typography.bodySmall)
        }
        if (error.isNotBlank()) {
            Text(
                text = error,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.error,
            )
        }

        Text("2. Peer-to-Peer (phone ↔ phone) — secondary", style = MaterialTheme.typography.titleMedium)
        Text(
            text = "Sync directly between two phones over Wi-Fi/LAN, a USB bundle or Bluetooth. " +
                "USB bundles and Bluetooth are offline fallbacks; Wi-Fi/LAN remains the primary " +
                "transport for desktop full audio transfer.",
            style = MaterialTheme.typography.bodySmall,
        )
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            PeerTransport.entries.forEach { option ->
                WinampBevelButton(
                    label = option.label,
                    onClick = { peerTransport = option },
                    active = peerTransport == option,
                    modifier = Modifier.weight(1f),
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = peerCode,
                onValueChange = { savePeerCode(it) },
                label = { Text("Pairing code (phone ↔ phone)") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            WinampBevelButton(
                label = "New code",
                onClick = { savePeerCode(randomPeerCode()) },
            )
        }

        when (peerTransport) {
            PeerTransport.WIFI -> {
                Text("Wi-Fi/LAN peer sync (phone ↔ phone)", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = "Both phones on the same network. Host on one phone, enter its pairing " +
                        "token on the other, then tap a discovered peer to sync.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Text("Pairing token: ${peerCode.trim()}", style = MaterialTheme.typography.bodySmall)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = if (wifiPeerHosting) "Hosting Peer Sync…" else "Host Peer Sync",
                        onClick = { startWifiPeerHosting() },
                        enabled = !wifiPeerHosting && !wifiPeerBusy,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Stop hosting",
                        onClick = { stopWifiPeerHosting() },
                        enabled = wifiPeerHosting,
                        modifier = Modifier.weight(1f),
                    )
                }
                WinampBevelButton(
                    label = if (wifiPeerBusy) "Finding Peers…" else "Find Peers",
                    onClick = { findWifiPeers() },
                    enabled = !wifiPeerBusy,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (wifiPeers.isNotEmpty()) {
                    Text("Peer phones (tap to sync)", style = MaterialTheme.typography.titleSmall)
                    wifiPeers.forEach { peer ->
                        WinampBevelButton(
                            label = "${peer.device} — ${peer.host}:${peer.port}",
                            onClick = { syncWithPeer(peer) },
                            enabled = !wifiPeerBusy,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                } else if (wifiPeersSearched) {
                    Text("No peer phones listed yet.", style = MaterialTheme.typography.bodySmall)
                }
                if (wifiPeerBusy) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
                if (wifiPeerStatus.isNotBlank()) {
                    Text(text = wifiPeerStatus, style = MaterialTheme.typography.bodySmall)
                }
                if (wifiPeerError.isNotBlank()) {
                    Text(
                        text = wifiPeerError,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }

            PeerTransport.USB -> {
                Text("2. USB / shared folder bundle (offline fallback)", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = "A USB bundle is a plain folder with soundgiraffe-sync.json, audio/ and playlists/. " +
                        "Copy it between phones over USB/OTG or shared storage. " +
                        "See docs/BLUETOOTH-USB-SYNC.md.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = usbRoot,
                        onValueChange = { usbRoot = it },
                        label = { Text("USB / shared folder root") },
                        singleLine = true,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Browse",
                        onClick = {
                            pendingUsbAction = null
                            pickUsbRoot.launch(null)
                        },
                        enabled = !fallbackBusy,
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = "Export My Bundle for Peer",
                        onClick = { requestUsbBundle("export") },
                        enabled = !fallbackBusy,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Import Peer Bundle",
                        onClick = { requestUsbBundle("import") },
                        enabled = !fallbackBusy,
                        modifier = Modifier.weight(1f),
                    )
                }
                if (fallbackBusy) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
                if (fallbackStatus.isNotBlank()) {
                    Text(text = fallbackStatus, style = MaterialTheme.typography.bodySmall)
                }
                if (fallbackError.isNotBlank()) {
                    Text(
                        text = fallbackError,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }

            PeerTransport.BLUETOOTH -> {
                Text("3. Bluetooth peer-to-peer — offline fallback", style = MaterialTheme.typography.titleSmall)
                Text(
                    text = "Phone-to-phone offline sync over Bluetooth SPP: exchanges playlists, tracks, " +
                        "audio files and metadata directly with another phone running SoundGiraffe, " +
                        "with no desktop or Wi-Fi network. Pair the phones in Android Settings first.",
                    style = MaterialTheme.typography.bodySmall,
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    WinampBevelButton(
                        label = if (btHosting) "Hosting Bluetooth Sync…" else "Host Bluetooth Sync",
                        onClick = { startBluetoothHosting() },
                        enabled = !btHosting && !btBusy,
                        modifier = Modifier.weight(1f),
                    )
                    WinampBevelButton(
                        label = "Stop hosting",
                        onClick = { stopBluetoothHosting() },
                        enabled = btHosting,
                        modifier = Modifier.weight(1f),
                    )
                }
                WinampBevelButton(
                    label = "Sync with Paired Phone",
                    onClick = { loadPairedPhones() },
                    enabled = !btBusy,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (btShowDevices && btPairedDevices.isNotEmpty()) {
                    Text("Paired phones (tap to sync)", style = MaterialTheme.typography.titleSmall)
                    btPairedDevices.forEach { device ->
                        val label = try {
                            "${device.name ?: device.address} — ${device.address}"
                        } catch (_: SecurityException) {
                            device.address
                        }
                        WinampBevelButton(
                            label = label,
                            onClick = { syncWithPairedPhone(device) },
                            enabled = !btBusy,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                if (btBusy) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
                if (btProgress.isNotBlank()) {
                    Text(text = btProgress, style = MaterialTheme.typography.bodySmall)
                }
                if (btStatus.isNotBlank()) {
                    Text(text = btStatus, style = MaterialTheme.typography.bodySmall)
                }
                if (btSummary.isNotBlank()) {
                    Text(text = btSummary, style = MaterialTheme.typography.bodySmall)
                }
                if (btError.isNotBlank()) {
                    Text(
                        text = btError,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        }
    }
}

private enum class PeerTransport(val label: String) {
    WIFI("Wi-Fi/LAN"),
    USB("USB bundle"),
    BLUETOOTH("Bluetooth"),
}

private fun loadOrCreatePeerCode(context: Context): String {
    val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    return prefs.getString(KEY_PEER_PAIRING_CODE, null)?.takeIf { it.isNotBlank() }
        ?: randomPeerCode().also { code ->
            prefs.edit().putString(KEY_PEER_PAIRING_CODE, code).apply()
        }
}

private fun randomPeerCode(): String {
    val alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789"
    val random = SecureRandom()
    return buildString(6) { repeat(6) { append(alphabet[random.nextInt(alphabet.length)]) } }
}

private fun PeerSyncSummary.format(): String =
    "Peer sync with ${peerDevice.ifBlank { "phone" }}: " +
        "$tracksReceived tracks, $filesReceived files, $bytesReceived bytes received, " +
        "$playlistsReceived playlists, $stationsReceived stations, $ratingsReceived ratings, " +
        "$filesSent files sent, $bytesSent bytes sent, $conflicts conflicts" +
        if (errors.isEmpty()) "" else " (${errors.size} errors)"

private fun formatBundleResult(action: String, root: File, result: BundleResult): String {
    val verb = if (action == "export") "Exported" else "Imported"
    val location = File(root, UsbSyncManager.BUNDLE_DIR).absolutePath
    return "$verb USB bundle in $location: ${result.tracks} tracks, ${result.playlists} playlists, " +
        "${result.stations} stations, ${result.filesCopied} files copied, ${result.conflicts} conflicts" +
        if (result.errors.isEmpty()) "" else " (${result.errors.size} errors)"
}

private fun SyncSummary.format(): String {
    val playlists = playlistsSent + playlistsReceived
    val tracks = tracksSent + tracksReceived
    val files = filesSent + filesReceived
    val totalBytes = bytesSent + bytesReceived
    return "Bluetooth peer sync with ${peerDevice.ifBlank { "paired phone" }}: " +
        "$playlists playlists ($playlistsSent sent, $playlistsReceived received), " +
        "$tracks tracks ($tracksSent sent, $tracksReceived received), " +
        "$files files, $totalBytes bytes" +
        if (errors.isEmpty()) "" else " (${errors.size} errors)"
}

private fun resolveDocumentTreeFile(uri: Uri): File? {
    if (uri.scheme == "file") return uri.path?.let(::File)?.takeIf { it.isDirectory }
    val documentId = runCatching { DocumentsContract.getDocumentId(uri) }.getOrNull() ?: return null
    val parts = documentId.split(":", limit = 2)
    val volume = parts.firstOrNull() ?: return null
    val relative = parts.getOrNull(1).orEmpty()
    val base = when (volume) {
        "primary", "home" -> Environment.getExternalStorageDirectory()
        else -> File("/storage/$volume").takeIf { it.isDirectory } ?: return null
    }
    val root = if (relative.isEmpty()) base else File(base, relative)
    return root.takeIf { it.isDirectory }
}

private data class FullSyncResult(
    val tracks: Int,
    val playlists: Int,
    val downloaded: Int,
    val uploaded: Int,
    val conflicts: Int,
    val errors: List<String>,
) {
    fun toStatus(): String =
        "Full sync: $tracks tracks, $playlists playlists, $downloaded downloaded, " +
            "$uploaded uploaded, $conflicts conflicts" +
            if (errors.isEmpty()) "" else " (${errors.size} errors)"
}

private data class FileInfo(val sizeBytes: Long, val mtimeMs: Long, val available: Boolean)
private data class DownloadJob(val track: Track, val dest: File, val needsDownload: Boolean)
private data class DownloadOutcome(val job: DownloadJob, val downloaded: Boolean, val error: String?)

private suspend fun performFullSync(
    client: SyncClient,
    context: Context,
    repository: LibraryRepository,
    prefs: SharedPreferences,
    onProgress: (String) -> Unit,
): FullSyncResult {
    val errors = mutableListOf<String>()
    onProgress("Fetching sync state…")
    val state = client.fetchSyncState()
    val libraryRevision = state.optLong("library_revision")
    val playlistRevision = state.optLong("playlist_revision")
    val deviceId = prefs.getString(KEY_DEVICE_ID, null)?.takeIf { it.isNotBlank() }
        ?: UUID.randomUUID().toString()
    prefs.edit()
        .putLong(KEY_LIBRARY_REVISION, libraryRevision)
        .putLong(KEY_PLAYLIST_REVISION, playlistRevision)
        .putString(KEY_DEVICE_ID, deviceId)
        .apply()

    val localPlaylistsBefore = repository.playlists()
    val localStations = repository.radioStations()

    val tracks = state.optJSONArray("tracks").orEmptyObjects().map { parseTrack(it) }
    val radio = state.optJSONArray("radio").orEmptyObjects().map { parseStation(it) }
    val skins = state.optJSONArray("skins").orEmptyObjects().map { parseSkin(it) }
    val favorites = state.optJSONArray("radio_favorites")?.let { arr ->
        (0 until arr.length()).map { arr.optString(it) }.toSet()
    } ?: runCatching { client.fetchLibrary().radioFavorites.toSet() }.getOrNull()
    val serverPlaylists = state.optJSONArray("playlists").orEmptyObjects().mapNotNull { obj ->
        try {
            parseServerPlaylist(obj, tracks)
        } catch (e: Exception) {
            errors += "Playlist ${obj.optString("name")}: ${e.message ?: "invalid"}"
            null
        }
    }
    val fileInfo = HashMap<String, FileInfo>()
    state.optJSONArray("files").orEmptyObjects().forEach { obj ->
        val id = obj.optString("track_id")
        if (id.isNotBlank()) {
            fileInfo[id] = FileInfo(
                sizeBytes = obj.optLong("size_bytes"),
                mtimeMs = obj.optLong("mtime_ms"),
                available = obj.optBoolean("available", true),
            )
        }
    }

    val musicDir = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)
        ?: throw IOException("Music directory unavailable")
    val expectedNames = HashSet<String>()
    val localPaths = HashMap<String, String>()
    val syncedMtimes = HashMap<String, Long>()
    val downloadJobs = LinkedHashMap<String, DownloadJob>()
    tracks.forEach { track ->
        val info = fileInfo[track.id]
        if (track.id.isBlank() || (info != null && !info.available)) return@forEach
        val fileName = "${safeName(track.id)}.${extensionOf(track.path)}"
        expectedNames += fileName
        val dest = File(musicDir, fileName)
        val key = dest.absolutePath
        if (key in downloadJobs) return@forEach
        val recordedMtime = prefs.getLong(KEY_SYNCED_MTIME_PREFIX + track.id, -1L)
        val sizeChanged = info != null && info.sizeBytes > 0 && dest.length() != info.sizeBytes
        val mtimeChanged = info != null && info.mtimeMs > 0 && info.mtimeMs != recordedMtime
        downloadJobs[key] = DownloadJob(
            track = track,
            dest = dest,
            needsDownload = !dest.isFile || sizeChanged || mtimeChanged,
        )
    }
    onProgress(
        "Downloading ${downloadJobs.values.count { it.needsDownload }} of ${downloadJobs.size} " +
            "audio files (up to $MAX_PARALLEL_DOWNLOADS parallel)…",
    )
    val outcomes = coroutineScope {
        val permits = Semaphore(MAX_PARALLEL_DOWNLOADS)
        downloadJobs.values.map { job ->
            async(Dispatchers.IO) {
                permits.withPermit {
                    val label = job.track.title.ifBlank { job.track.id }
                    var transferred = false
                    var failure: String? = null
                    try {
                        if (job.needsDownload) {
                            var lastStep = -1
                            client.downloadTrack(job.track.id, job.dest) { written, total ->
                                val step = if (total > 0) ((written * 100 / total) / 10).toInt()
                                else (written / (512L * 1024)).toInt()
                                if (step != lastStep) {
                                    lastStep = step
                                    val suffix = if (total > 0) " ${(written * 100 / total).coerceAtMost(100L)}%" else ""
                                    onProgress("Downloading $label$suffix")
                                }
                            }
                            transferred = true
                        }
                        scanAudio(context, job.dest)
                    } catch (e: Exception) {
                        failure = "Download $label: ${e.message ?: "failed"}"
                    }
                    DownloadOutcome(job, transferred, failure)
                }
            }
        }.awaitAll()
    }
    val readyDests = HashSet<String>()
    var downloaded = 0
    outcomes.forEach { outcome ->
        if (outcome.error != null) errors += outcome.error
        else readyDests += outcome.job.dest.absolutePath
        if (outcome.downloaded) downloaded++
    }
    tracks.forEach { track ->
        val key = File(musicDir, "${safeName(track.id)}.${extensionOf(track.path)}").absolutePath
        if (key !in readyDests) return@forEach
        localPaths[track.id] = key
        val info = fileInfo[track.id]
        if (info != null && info.mtimeMs > 0) syncedMtimes[track.id] = info.mtimeMs
    }
    if (syncedMtimes.isNotEmpty()) {
        val editor = prefs.edit()
        syncedMtimes.forEach { (id, mtime) -> editor.putLong(KEY_SYNCED_MTIME_PREFIX + id, mtime) }
        editor.apply()
    }

    onProgress("Applying metadata…")
    val resolvedTracks = tracks.map { t ->
        val path = localPaths[t.id]
        if (path != null) t.copy(path = path, uri = android.net.Uri.fromFile(File(path)).toString()) else t
    }
    val mergedPlaylists = LinkedHashMap<String, Playlist>()
    localPlaylistsBefore.forEach { mergedPlaylists[it.name] = it }
    serverPlaylists.forEach { mergedPlaylists[it.name] = it }
    val playlistsToApply = mergedPlaylists.values.toList()
    repository.applySyncPayload(
        SyncPayload(resolvedTracks, playlistsToApply, radio, favorites.orEmpty().toList(), skins, NowPlayingState()),
    )
    repository.savePlaylists(playlistsToApply)
    if (radio.isNotEmpty()) repository.saveRadioStations(radio)
    if (skins.isNotEmpty()) repository.setCustomSkin(skins.first())
    if (favorites != null) {
        prefs.edit().putStringSet("radio_favorites", favorites).apply()
    }

    onProgress("Pushing local changes…")
    val now = System.currentTimeMillis()
    val ratings = JSONArray()
    val playCounts = JSONArray()
    val pushedPlays = HashMap<String, Int>()
    for (key in prefs.all.keys) {
        if (key.startsWith("rating:")) {
            val id = key.removePrefix("rating:")
            val rating = prefs.getInt(key, 0)
            if (rating > 0) {
                ratings.put(JSONObject().put("track_id", id).put("rating", rating).put("modified_ms", now))
            }
        } else if (key.startsWith("plays:")) {
            val id = key.removePrefix("plays:")
            val count = prefs.getInt(key, 0)
            val alreadyPushed = prefs.getInt(KEY_PUSHED_PLAYS_PREFIX + id, 0)
            if (count > alreadyPushed) {
                playCounts.put(
                    JSONObject()
                        .put("track_id", id)
                        .put("delta", count - alreadyPushed)
                        .put("modified_ms", now),
                )
                pushedPlays[id] = count
            }
        }
    }

    val tracksById = repository.loadLocalTracks().associateBy { it.id } + resolvedTracks.associateBy { it.id }
    val serverPlaylistsById = serverPlaylists.associateBy { it.id }
    val localPlaylistChanges = localPlaylistsBefore.filter { p ->
        val server = serverPlaylistsById[p.id]
        server == null || server.name != p.name || server.trackIds != p.trackIds
    }
    val playlistsUpsert = JSONArray()
    localPlaylistChanges.forEach { p ->
        val sgpl = SgplPlaylist(
            format = SgplCodec.FORMAT,
            version = SgplCodec.VERSION,
            name = p.name,
            description = "",
            mixing = SgplMixing(),
            rules = null,
            entries = p.trackIds.map { id ->
                val t = tracksById[id]
                SgplEntry(
                    trackId = id,
                    path = t?.path.orEmpty(),
                    title = t?.title.orEmpty(),
                    artist = t?.artist.orEmpty(),
                    durationMs = t?.durationMs ?: 0L,
                    rating = t?.rating ?: 0,
                )
            },
            includes = emptyList(),
            tags = emptyList(),
        )
        val obj = JSONObject(SgplCodec.toJson(sgpl))
            .put("format", "sgpl")
            .put("modified_ms", now)
            .put("id", safeName(p.id.ifBlank { "sgpl-${stableHash(p.name)}" }))
        playlistsUpsert.put(obj)
    }
    val lastPlaylistIds = prefs.getString(KEY_SYNCED_PLAYLIST_IDS, null)?.let { text ->
        runCatching { JSONArray(text) }.getOrNull()?.let { arr ->
            (0 until arr.length()).map { arr.optString(it) }.toSet()
        }
    } ?: emptySet()
    val currentPlaylistIds = localPlaylistsBefore.map { it.id }.filter { it.isNotBlank() }.toSet()
    val playlistsDelete = JSONArray()
    (lastPlaylistIds - currentPlaylistIds).forEach { playlistsDelete.put(it) }

    val serverStationUrls = radio.map { it.url }.toSet()
    val stationsUpsert = JSONArray()
    localStations.filter { it.url !in serverStationUrls }.forEach { s ->
        stationsUpsert.put(
            JSONObject()
                .put("id", s.id)
                .put("name", s.name)
                .put("url", s.url)
                .put("genre", s.genre)
                .put("country", s.country)
                .put("bitrate", s.bitrate),
        )
    }

    val delta = JSONObject()
        .put("device_id", deviceId)
        .put("base_library_revision", libraryRevision)
        .put("base_playlist_revision", playlistRevision)
        .put("ratings", ratings)
        .put("play_counts", playCounts)
        .put("playlists_upsert", playlistsUpsert)
        .put("playlists_delete", playlistsDelete)
        .put("stations_upsert", stationsUpsert)
    val response = client.pushDelta(delta)
    val conflicts = response.optJSONArray("conflicts")?.length() ?: 0
    val revisionEdit = prefs.edit()
        .putLong(KEY_LIBRARY_REVISION, response.optLong("library_revision", libraryRevision))
        .putLong(KEY_PLAYLIST_REVISION, response.optLong("playlist_revision", playlistRevision))
        .putString(KEY_SYNCED_PLAYLIST_IDS, stringArray(currentPlaylistIds).toString())
    pushedPlays.forEach { (id, count) -> revisionEdit.putInt(KEY_PUSHED_PLAYS_PREFIX + id, count) }
    revisionEdit.apply()

    onProgress("Checking local recordings…")
    val uploadedFiles = readUploadedFiles(prefs)
    var uploaded = 0
    musicDir.listFiles()?.filter { it.isFile }?.forEach { file ->
        val name = file.name
        val ext = file.extension.lowercase()
        if (name in expectedNames || ext !in AUDIO_EXTENSIONS ||
            file.length() <= 0L || file.length() > SyncClient.MAX_TRACK_BYTES
        ) {
            return@forEach
        }
        val mtime = file.lastModified()
        if (uploadedFiles[name] == mtime) return@forEach
        onProgress("Uploading $name…")
        try {
            val trackId = safeName(name.substringBeforeLast(".", name))
            client.uploadTrack(trackId, file, audioMeta(context, file, name))
            uploadedFiles[name] = mtime
            uploaded++
        } catch (e: Exception) {
            errors += "Upload $name: ${e.message ?: "failed"}"
        }
    }
    val uploadedJson = JSONObject()
    uploadedFiles.forEach { (name, mtime) -> uploadedJson.put(name, mtime) }
    prefs.edit().putString(KEY_UPLOADED_FILES, uploadedJson.toString()).apply()

    return FullSyncResult(
        tracks = resolvedTracks.size,
        playlists = playlistsToApply.size,
        downloaded = downloaded,
        uploaded = uploaded,
        conflicts = conflicts,
        errors = errors,
    )
}

private fun readUploadedFiles(prefs: SharedPreferences): MutableMap<String, Long> {
    val text = prefs.getString(KEY_UPLOADED_FILES, null) ?: return mutableMapOf()
    val obj = runCatching { JSONObject(text) }.getOrNull() ?: return mutableMapOf()
    val out = mutableMapOf<String, Long>()
    obj.keys().forEach { key -> out[key] = obj.optLong(key) }
    return out
}

private fun audioMeta(context: Context, file: File, name: String): Map<String, String> {
    var title = name.substringBeforeLast(".", name).replace('_', ' ').trim().ifBlank { name }
    var artist = ""
    var album = ""
    var year = ""
    val cursor = context.contentResolver.query(
        MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
        arrayOf(
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.YEAR,
        ),
        "${MediaStore.Audio.Media.DATA}=?",
        arrayOf(file.absolutePath),
        null,
    )
    cursor?.use { c ->
        if (c.moveToFirst()) {
            title = c.getString(0)?.takeIf { it.isNotBlank() } ?: title
            artist = c.getString(1) ?: ""
            album = c.getString(2) ?: ""
            year = c.getInt(3).takeIf { it > 0 }?.toString() ?: ""
        }
    }
    return mapOf(
        "ext" to file.extension.lowercase(),
        "title" to title,
        "artist" to artist,
        "album" to album,
        "genre" to "",
        "year" to year,
    )
}

private fun scanAudio(context: Context, file: File) {
    MediaScannerConnection.scanFile(context, arrayOf(file.absolutePath), null, null)
}

private fun parseTrack(obj: JSONObject): Track = Track(
    id = obj.optString("id"),
    title = obj.optString("title"),
    artist = obj.optString("artist"),
    album = obj.optString("album"),
    genre = obj.optString("genre"),
    year = obj.optInt("year"),
    durationMs = obj.optLong("duration_ms"),
    rating = obj.optInt("rating"),
    playCount = obj.optInt("play_count"),
    uri = obj.optString("path"),
    path = obj.optString("path"),
)

private fun parseStation(obj: JSONObject): RadioStation = RadioStation(
    id = obj.optString("id"),
    name = obj.optString("name"),
    url = obj.optString("url"),
    genre = obj.optString("genre"),
    country = obj.optString("country"),
    bitrate = obj.optInt("bitrate"),
)

private fun parseSkin(obj: JSONObject): SkinPalette {
    val p = obj.optJSONObject("palette") ?: obj
    return SkinPalette(
        name = p.optString("name", "Winamp Classic"),
        author = p.optString("author"),
        dark = p.optBoolean("dark"),
        chrome = p.optString("chrome", "#6E727A"),
        panel = p.optString("panel", "#5A5E66"),
        raised = p.optString("raised", "#8A8F98"),
        lcd_bg = p.optString("lcd_bg", "#0A120A"),
        lcd_fg = p.optString("lcd_fg", "#5BEB5B"),
        accent = p.optString("accent", "#7AD86E"),
        text = p.optString("text", "#F2F2EE"),
        bevel_light = p.optString("bevel_light", "#B4BAC2"),
        bevel_dark = p.optString("bevel_dark", "#363940"),
    )
}

private fun parseServerPlaylist(obj: JSONObject, tracks: List<Track>): Playlist {
    val json = JSONObject(obj.toString())
    if (!json.has("format")) json.put("format", SgplCodec.FORMAT)
    if (json.optInt("version", SgplCodec.VERSION) != SgplCodec.VERSION) {
        json.put("version", SgplCodec.VERSION)
    }
    val sgpl = SgplCodec.fromJson(json.toString())
    val entries = sgpl.entries.map { it.trackId }.filter { it.isNotBlank() }
    val trackIds = if (entries.isEmpty() && sgpl.rules != null) {
        SgplCodec.evaluateRules(sgpl.rules, tracks).map { it.id }
    } else {
        entries
    }
    val id = obj.optString("id").ifBlank { "pl-${stableHash(sgpl.name)}" }
    return Playlist(id = id, name = sgpl.name, trackIds = trackIds, auto = sgpl.rules != null)
}

private fun safeName(raw: String): String {
    val cleaned = buildString(raw.length) {
        for (c in raw.trim()) {
            append(if (c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c == '-' || c == '_') c else '_')
        }
    }
    return cleaned.take(96).ifBlank { stableHash(raw) }
}

private fun extensionOf(path: String): String {
    val name = path.substringAfterLast("/").substringAfterLast("\\")
    val raw = name.substringAfterLast(".", "").lowercase()
    val ext = raw.takeWhile { it in 'a'..'z' || it in '0'..'9' }
    return ext.take(8).ifBlank { "mp3" }
}

private fun stableHash(value: String): String {
    var h = 0xcbf29ce484222325UL
    for (b in value.toByteArray(Charsets.UTF_8)) {
        h = (h xor (b.toULong() and 0xffUL)) * 0x100000001b3UL
    }
    return h.toString(16)
}

private fun stringArray(values: Collection<String>): JSONArray {
    val arr = JSONArray()
    values.forEach { arr.put(it) }
    return arr
}

private fun JSONArray?.orEmptyObjects(): List<JSONObject> =
    if (this == null) emptyList() else (0 until length()).mapNotNull { optJSONObject(it) }
