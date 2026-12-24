package com.sebparoc.sviewer

import android.app.Activity
import android.content.Context
import android.content.Intent

/** The two ways to a PC, its screen and its terminals, and how each says which PC it is for. */
object PcActivities {
    private const val EXTRA_HOST = "host"
    private const val EXTRA_PORT = "port"

    fun screen(context: Context, host: String, port: Int) = intent(context, RemoteActivity::class.java, host, port)

    fun terminal(context: Context, host: String, port: Int) = intent(context, TerminalActivity::class.java, host, port)

    /** (To the front if it is open already: going to and fro doesn't pile them up.) */
    private fun intent(context: Context, to: Class<out Activity>, host: String, port: Int) =
        Intent(context, to).putExtra(EXTRA_HOST, host).putExtra(EXTRA_PORT, port).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)

    /** The PC [activity] was opened for, as it is saved, or by its address while it isn't yet. */
    fun which(activity: Activity): SavedHost {
        val host = activity.intent.getStringExtra(EXTRA_HOST) ?: ""
        val port = activity.intent.getIntExtra(EXTRA_PORT, 7788)
        val pc = SavedHosts.load(activity).find { it.address == host && it.port == port } ?: SavedHost(host, host, port)
        return pc.copy(pin = pc.pin.ifEmpty { Prefs(activity).oldPin })
    }
}
