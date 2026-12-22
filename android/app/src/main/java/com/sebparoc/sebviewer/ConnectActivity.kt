package com.sebparoc.sebviewer

import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.sebparoc.sebviewer.ui.ConnectScreen
import com.sebparoc.sebviewer.ui.Pc
import com.sebparoc.sebviewer.ui.SebTheme
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.Executors

/** The list of PCs: those saved, and those found on this Wi-Fi. */
class ConnectActivity : ComponentActivity() {
    private lateinit var prefs: Prefs
    private lateinit var discovery: HostDiscovery
    private var pcs by mutableStateOf<List<Pc>>(emptyList())
    private var theme by mutableStateOf("")
    private var discovered: List<HostDiscovery.Host> = emptyList()
    /** Whether each saved PC answered the last time it was asked. */
    private val online = HashMap<String, Boolean>()
    private val probes = Executors.newCachedThreadPool()
    private val main = Handler(Looper.getMainLooper())
    private val probeTick = object : Runnable {
        override fun run() {
            pcs.filter { !it.discovered }.forEach(::probe)
            main.postDelayed(this, PROBE_EVERY_MS)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        prefs = Prefs(this)
        theme = prefs.theme
        discovery = HostDiscovery(this) { discovered = it; rebuild() }
        setContent {
            SebTheme(theme) {
                ConnectScreen(
                    pcs, theme,
                    onTheme = { theme = it; prefs.theme = it },
                    onConnect = ::connectTo,
                    onForget = { SavedHosts.forget(this, SavedHost(it.name, it.address, it.port)); rebuild() },
                )
            }
        }
    }

    override fun onStart() {
        super.onStart()
        discovered = emptyList()
        rebuild()
        discovery.start()
        probeTick.run()
    }

    override fun onStop() {
        main.removeCallbacks(probeTick)
        discovery.stop()
        super.onStop()
    }

    override fun onDestroy() {
        probes.shutdownNow()
        super.onDestroy()
    }

    /** One list out of the saved PCs, last used first, and the ones found on this Wi-Fi. */
    private fun rebuild() {
        val found = discovered.associateBy { "${it.address}:${it.port}" }
        val saved = SavedHosts.load(this).map { h ->
            val key = "${h.address}:${h.port}"
            Pc(h.name, h.address, h.port, key in found, saved = true, online = if (key in found) true else online[key])
        }
        val known = saved.mapTo(HashSet()) { it.key }
        val new = found.filterKeys { it !in known }.values
            .map { Pc(it.name, it.address, it.port, discovered = true, saved = false, online = true) }
        pcs = saved + new
    }

    /** A quick TCP connection, so that a saved PC shows whether it answers before it is tapped. */
    private fun probe(pc: Pc) {
        probes.execute {
            val ok = try {
                Socket().use { it.connect(InetSocketAddress(pc.address, pc.port), 2000); true }
            } catch (_: Exception) { false }
            main.post {
                online[pc.key] = ok
                pcs = pcs.map { if (it.key == pc.key && !it.discovered) it.copy(online = ok) else it }
            }
        }
    }

    private fun connectTo(address: String, port: Int) {
        startActivity(
            Intent(this, RemoteActivity::class.java)
                .putExtra(RemoteActivity.EXTRA_HOST, address)
                .putExtra(RemoteActivity.EXTRA_PORT, port),
        )
    }

    private companion object {
        const val PROBE_EVERY_MS = 5000L
    }
}
