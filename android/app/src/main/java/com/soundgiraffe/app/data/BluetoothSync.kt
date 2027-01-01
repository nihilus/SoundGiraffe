package com.soundgiraffe.app.data

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothServerSocket
import android.bluetooth.BluetoothSocket
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.charset.StandardCharsets
import java.util.UUID
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Bluetooth SPP transport for Android ↔ desktop sync.
 *
 * Messages are UTF-8, newline-delimited JSON objects carrying the same payloads
 * as the HTTP sync API (`src/sync.rs`), and each line is bounded at 1 MiB.
 *
 * Callers must declare `android.permission.BLUETOOTH_CONNECT` and
 * `android.permission.BLUETOOTH_SCAN` in the manifest and request them at
 * runtime on Android 12 (API 31)+ before calling these methods:
 * `BLUETOOTH_CONNECT` is needed for adapter state, remote devices, RFCOMM
 * sockets and server sockets; `BLUETOOTH_SCAN` is needed to cancel discovery
 * before connecting. Missing permissions produce `false`, `null` or a failed
 * `Result` rather than a `SecurityException`.
 */
object BluetoothSync {
    val SPP_UUID: UUID = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")

    private const val SERVICE_NAME = "SoundGiraffe"
    private const val MAX_LINE_BYTES = 1024 * 1024
    private const val READ_CHUNK_BYTES = 8192
    private const val RESPONSE_TIMEOUT_MSEC = 30_000L

    /** True when this device has a Bluetooth adapter and permission to use it. */
    fun isAvailable(): Boolean = try {
        BluetoothAdapter.getDefaultAdapter() != null
    } catch (_: SecurityException) {
        false
    }

    /** Opens an SPP client connection and delivers each received JSON line on a daemon thread. */
    fun connect(address: String, onLine: (String) -> Unit): BluetoothSocket? =
        connect(address, onLine) {}

    private fun connect(
        address: String,
        onLine: (String) -> Unit,
        onClosed: () -> Unit,
    ): BluetoothSocket? {
        if (!BluetoothAdapter.checkBluetoothAddress(address)) return null
        val adapter = try {
            BluetoothAdapter.getDefaultAdapter()
        } catch (_: SecurityException) {
            return null
        } ?: return null
        try {
            if (!adapter.isEnabled) return null
        } catch (_: SecurityException) {
            return null
        }
        try {
            adapter.cancelDiscovery()
        } catch (_: SecurityException) {
            // Discovery cancellation is best-effort; connection can still proceed.
        }
        return try {
            val device = adapter.getRemoteDevice(address)
            val socket = device.createRfcommSocketToServiceRecord(SPP_UUID)
            try {
                socket.connect()
            } catch (_: IOException) {
                closeQuietly(socket)
                return null
            }
            Thread({ readLines(socket, onClosed, onLine) }, "sg-bt-client").apply { isDaemon = true }.start()
            socket
        } catch (_: SecurityException) {
            null
        } catch (_: IOException) {
            null
        }
    }

    /** Writes one newline-terminated JSON sync message, flushing before returning. */
    fun send(socket: BluetoothSocket, jsonLine: String): Result<Unit> = runCatching {
        if (jsonLine.indexOf('\n') >= 0 || jsonLine.indexOf('\r') >= 0) {
            throw IllegalArgumentException("JSON line must not contain line breaks")
        }
        val bytes = (jsonLine + "\n").toByteArray(StandardCharsets.UTF_8)
        if (bytes.size - 1 > MAX_LINE_BYTES) {
            throw IOException("JSON line exceeds $MAX_LINE_BYTES bytes")
        }
        synchronized(socket) {
            val output = socket.outputStream
            output.write(bytes)
            output.flush()
        }
    }

    /**
     * Connects to `address`, sends one newline-terminated JSON line built by
     * `messageFactory`, reads one response line bounded at 1 MiB and closes the socket.
     * Delivers the successful response to `onResult` as well as returning it.
     */
    fun syncOverSpp(
        address: String,
        messageFactory: () -> String,
        onResult: (String) -> Unit,
    ): Result<String> {
        if (!BluetoothAdapter.checkBluetoothAddress(address)) {
            return Result.failure(IllegalArgumentException("Invalid Bluetooth address: $address"))
        }
        val adapter = try {
            BluetoothAdapter.getDefaultAdapter()
        } catch (e: SecurityException) {
            return Result.failure(bluetoothPermissionError("checking Bluetooth adapter", e))
        } ?: return Result.failure(IOException("Bluetooth is not available on this device"))
        try {
            if (!adapter.isEnabled) {
                return Result.failure(IOException("Bluetooth is disabled"))
            }
        } catch (e: SecurityException) {
            return Result.failure(bluetoothPermissionError("checking Bluetooth adapter", e))
        }

        val responses = LinkedBlockingQueue<Result<String>>()
        val socket = try {
            connect(address, { line -> responses.offer(Result.success(line)) }) {
                responses.offer(
                    Result.failure(
                        IOException("Bluetooth SPP connection closed before a response arrived (peer disconnected or response exceeded $MAX_LINE_BYTES bytes)")
                    )
                )
            }
        } catch (e: SecurityException) {
            return Result.failure(bluetoothPermissionError("opening SPP connection", e))
        } catch (e: IOException) {
            return Result.failure(IOException("Bluetooth SPP connection to $address failed: ${e.message ?: "I/O error"}", e))
        } ?: return Result.failure(
            IOException("Could not connect to $address over Bluetooth SPP; pair the device and start the desktop sync server")
        )

        val outcome = try {
            val message = try {
                messageFactory()
            } catch (e: Exception) {
                return Result.failure(IOException("Could not build Bluetooth sync message: ${e.message ?: "unknown error"}", e))
            }
            val sent = send(socket, message)
            if (sent.isFailure) {
                val error = sent.exceptionOrNull()!!
                return Result.failure(
                    if (error is SecurityException) {
                        bluetoothPermissionError("sending sync message", error)
                    } else {
                        IOException("Bluetooth SPP send failed: ${error.message ?: "I/O error"}", error)
                    }
                )
            }
            responses.poll(RESPONSE_TIMEOUT_MSEC, TimeUnit.MILLISECONDS)
                ?: Result.failure(IOException("Timed out after ${RESPONSE_TIMEOUT_MSEC / 1000}s waiting for a Bluetooth SPP response"))
        } catch (e: SecurityException) {
            Result.failure(bluetoothPermissionError("syncing over SPP", e))
        } catch (e: IOException) {
            Result.failure(IOException("Bluetooth SPP sync failed: ${e.message ?: "I/O error"}", e))
        } finally {
            closeQuietly(socket)
        }
        if (outcome.isSuccess) onResult(outcome.getOrThrow())
        return outcome
    }

    private fun bluetoothPermissionError(action: String, e: SecurityException): IOException =
        IOException("Bluetooth permission denied (BLUETOOTH_CONNECT) while $action: ${e.message ?: "access denied"}", e)

    /** Listens for SPP clients and replies to each JSON line with `callback(line)`. */
    fun startServer(callback: (String) -> String): BluetoothServerSocket? {
        val adapter = try {
            BluetoothAdapter.getDefaultAdapter()
        } catch (_: SecurityException) {
            return null
        } ?: return null
        val server = try {
            adapter.listenUsingRfcommWithServiceRecord(SERVICE_NAME, SPP_UUID)
        } catch (_: SecurityException) {
            return null
        } catch (_: IOException) {
            return null
        }
        Thread({
            try {
                while (true) {
                    val socket = try {
                        server.accept()
                    } catch (_: IOException) {
                        break
                    } catch (_: SecurityException) {
                        break
                    } ?: break
                    handleClient(socket, callback)
                }
            } finally {
                closeQuietly(server)
            }
        }, "sg-bt-server").apply { isDaemon = true }.start()
        return server
    }

    private fun handleClient(socket: BluetoothSocket, callback: (String) -> String) {
        try {
            readLines(socket) { line ->
                val response = try {
                    callback(line)
                } catch (_: Exception) {
                    """{"error":"sync handler failed"}"""
                }
                send(socket, response)
            }
        } finally {
            closeQuietly(socket)
        }
    }

    private fun readLines(
        socket: BluetoothSocket,
        onClosed: () -> Unit = {},
        onLine: (String) -> Unit,
    ) {
        val input = try {
            socket.inputStream
        } catch (_: IOException) {
            return
        }
        val pending = ByteArrayOutputStream()
        val buffer = ByteArray(READ_CHUNK_BYTES)
        try {
            while (true) {
                val n = try {
                    input.read(buffer)
                } catch (_: SecurityException) {
                    break
                }
                if (n < 0) break
                var start = 0
                while (start < n) {
                    var nl = start
                    while (nl < n && buffer[nl] != '\n'.code.toByte()) nl++
                    if (pending.size() + (nl - start) > MAX_LINE_BYTES) return
                    pending.write(buffer, start, nl - start)
                    if (nl < n) {
                        val line = String(pending.toByteArray(), StandardCharsets.UTF_8).trimEnd('\r')
                        pending.reset()
                        onLine(line)
                        start = nl + 1
                    } else {
                        start = n
                    }
                }
            }
        } catch (_: IOException) {
            // Link closed or device disconnected.
        } finally {
            closeQuietly(socket)
            onClosed()
        }
    }

    private fun closeQuietly(socket: BluetoothSocket) {
        try {
            socket.close()
        } catch (_: IOException) {
            // Already closed.
        } catch (_: SecurityException) {
            // Permission revoked; nothing else to release.
        }
    }

    private fun closeQuietly(server: BluetoothServerSocket) {
        try {
            server.close()
        } catch (_: IOException) {
            // Already closed.
        } catch (_: SecurityException) {
            // Permission revoked; nothing else to release.
        }
    }
}
