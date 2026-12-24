package com.sebparoc.sviewer

import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import okhttp3.Response
import org.json.JSONObject
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.util.concurrent.atomic.AtomicReference

/** Why a PC can't be reached, in words the screen has. */
enum class Trouble { REFUSED, SILENT, UNKNOWN_NAME, NO_ROUTE, NOT_S_VIEWER, OLD_HOST, ENDED, SAID }

/**
 * The connection to one PC for as long as its screen is open: signs in, comes back after a drop, and
 * rests while the app is in the background. Everything here runs on the main thread, but for the
 * callbacks of [RemoteClient].
 */
class RemoteSession(
    pc: SavedHost,
    private val connectivity: ConnectivityManager,
    private val events: Events,
    /** The PC's terminals instead of its screen. */
    val terminal: Boolean = false,
) : RemoteClient.Listener {
    val host = pc.address
    val port = pc.port
    private var pin = pc.pin

    interface Events {
        fun onConnected(name: String, pin: String)
        /** Shows [bitmap] and returns the one it no longer needs. */
        fun onPicture(bitmap: Bitmap): Bitmap? = bitmap
        fun onClipboard(text: String) {}
        fun onTerminal(said: Said) {}
        fun onDisconnected()
    }

    sealed interface Phase {
        data object Connecting : Phase
        data object Live : Phase
        data class Reconnecting(val attempt: Int) : Phase
        /** The host wants a PIN; [said] is its answer to the last one, or null if none was given. */
        data class NeedsPin(val said: String?) : Phase
        data class Failed(val trouble: Trouble, val said: String?) : Phase
    }

    data class Stats(val latencyMs: Long = -1, val fps: Int = 0, val kbps: Long = 0)

    var phase by mutableStateOf<Phase>(Phase.Connecting); private set
    var name by mutableStateOf(pc.name); private set
    var stats by mutableStateOf(Stats()); private set

    private val main = Handler(Looper.getMainLooper())
    private var client: RemoteClient? = null
    private var running = false
    private var everConnected = false
    private var attempts = 0
    private var frames = 0
    private var bytes = 0L

    // the newest picture that hasn't been shown yet, with the client whose memory it is
    private val pending = AtomicReference<Pair<RemoteClient, Bitmap>?>()

    private val retry = Runnable { connect() }
    private val ping = object : Runnable {
        override fun run() {
            send(JSONObject().put("t", "ping").put("ts", SystemClock.elapsedRealtime()))
            main.postDelayed(this, 2000)
        }
    }
    private val count = object : Runnable {
        override fun run() {
            stats = stats.copy(fps = frames, kbps = bytes / 1024)
            frames = 0; bytes = 0
            main.postDelayed(this, 1000)
        }
    }
    private val network = object : ConnectivityManager.NetworkCallback() {
        // another Wi-Fi, or mobile data after leaving it: no need to sit out the wait
        override fun onAvailable(network: Network) {
            main.post { if (running && phase is Phase.Reconnecting) { main.removeCallbacks(retry); connect() } }
        }
    }

    /** The activity is in front: connect, or pick up where it was. */
    fun start() {
        if (running) return
        running = true
        try { connectivity.registerDefaultNetworkCallback(network) } catch (_: RuntimeException) {}
        if (phase is Phase.NeedsPin || phase is Phase.Failed) return
        attempts = 0
        phase = if (everConnected) Phase.Reconnecting(1) else Phase.Connecting
        connect()
    }

    /** The activity is hidden: nothing is sent to a phone in a pocket. */
    fun stop() {
        if (!running) return
        running = false
        try { connectivity.unregisterNetworkCallback(network) } catch (_: RuntimeException) {}
        disconnect()
    }

    fun tryAgain(newPin: String? = null) {
        if (newPin != null) pin = newPin
        attempts = 0
        phase = Phase.Connecting
        if (running) connect()
    }

    fun send(obj: JSONObject) {
        client?.send(obj)
    }

    private fun connect() {
        disconnect()
        client = RemoteClient(host, port, pin, terminal, this).also { it.connect() }
    }

    private fun disconnect() {
        main.removeCallbacks(retry)
        main.removeCallbacks(ping)
        main.removeCallbacks(count)
        val had = client ?: return
        client = null
        had.close()
        pending.set(null)
        stats = Stats()
        events.onDisconnected()
    }

    /** Runs [block] on the main thread, unless [from] has been replaced by then. */
    private fun on(from: RemoteClient, block: () -> Unit) {
        main.post { if (from === client) block() }
    }

    override fun onHello(client: RemoteClient, name: String, terminal: Boolean) = on(client) {
        this.name = name
        if (this.terminal && !terminal) {
            disconnect()
            phase = Phase.Failed(Trouble.OLD_HOST, null)
            return@on
        }
        everConnected = true
        attempts = 0
        phase = Phase.Live
        events.onConnected(name, pin)
        ping.run()
        count.run()
    }

    override fun onFrame(client: RemoteClient, bitmap: Bitmap, bytes: Int) {
        // a phone that falls behind skips pictures: only the newest one is shown
        val waiting = pending.getAndSet(client to bitmap)
        if (waiting != null) waiting.first.recycle(waiting.second)
        main.post {
            if (client === this.client) {
                frames++
                this.bytes += bytes
            }
            val (from, newest) = pending.getAndSet(null) ?: return@post
            if (from === this.client) events.onPicture(newest)?.let(from::recycle)
        }
    }

    override fun onPong(client: RemoteClient, sentAt: Long) {
        val ms = SystemClock.elapsedRealtime() - sentAt
        on(client) { stats = stats.copy(latencyMs = ms) }
    }

    override fun onClipboard(client: RemoteClient, text: String) = on(client) { events.onClipboard(text) }

    override fun onTerminal(client: RemoteClient, said: Said) = on(client) { events.onTerminal(said) }

    override fun onRefused(client: RemoteClient, message: String) = on(client) {
        // the host's words for a wrong PIN and for too many wrong ones (PROTOCOL.md, section 2)
        val aboutPin = message.contains("PIN", ignoreCase = true) || message.contains("attempts")
        when {
            aboutPin -> {
                disconnect()
                phase = Phase.NeedsPin(message.takeIf { pin.isNotEmpty() || it.contains("attempts") })
            }
            else -> again(Trouble.SAID, message)
        }
    }

    override fun onLost(client: RemoteClient, cause: Throwable?, response: Response?) = on(client) {
        again(trouble(cause, response), cause?.message)
    }

    /** A dropped connection comes back by itself (mobile networks change a lot); one that never was doesn't. */
    private fun again(trouble: Trouble, said: String?) {
        disconnect()
        if (!everConnected || attempts >= WAITS_MS.size) {
            phase = Phase.Failed(trouble, said)
            return
        }
        val wait = WAITS_MS[attempts++]
        phase = Phase.Reconnecting(attempts)
        if (running) main.postDelayed(retry, wait)
    }

    companion object {
        private val WAITS_MS = longArrayOf(300, 1000, 2000, 3000, 5000, 5000, 5000, 5000)

        fun trouble(cause: Throwable?, response: Response?): Trouble {
            if (response != null) return Trouble.NOT_S_VIEWER
            var t = cause ?: return Trouble.ENDED
            while (true) {
                val text = t.message.orEmpty()
                when {
                    t is UnknownHostException || t is IllegalArgumentException -> return Trouble.UNKNOWN_NAME
                    t is NoRouteToHostException || "EHOSTUNREACH" in text || "ENETUNREACH" in text -> return Trouble.NO_ROUTE
                    t is SocketTimeoutException || "ETIMEDOUT" in text -> return Trouble.SILENT
                    "ECONNREFUSED" in text -> return Trouble.REFUSED
                }
                val next = t.cause
                if (next == null || next === t) return if (t is ConnectException) Trouble.SILENT else Trouble.ENDED
                t = next
            }
        }
    }
}
