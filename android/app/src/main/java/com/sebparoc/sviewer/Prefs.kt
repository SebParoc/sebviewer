package com.sebparoc.sviewer

import android.content.Context
import com.sebparoc.sviewer.ui.DEFAULT_THEME

/** The app's first name: another one here would lose the saved PCs. */
private const val FILE = "sebviewer"

class Prefs(context: Context) {
    private val sp = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    var host: String
        get() = sp.getString("host", "") ?: ""
        set(v) = sp.edit().putString("host", v).apply()

    var port: Int
        get() = sp.getInt("port", 7788)
        set(v) = sp.edit().putInt("port", v).apply()

    /** The one PIN the app kept for every PC, up to 0.8.3. */
    val oldPin: String get() = sp.getString("pin", "") ?: ""

    /** The id of the s-style theme the app wears. */
    var theme: String
        get() = sp.getString("theme", DEFAULT_THEME) ?: DEFAULT_THEME
        set(v) = sp.edit().putString("theme", v).apply()

    var quality: Int
        get() = sp.getInt("quality", 1)
        set(v) = sp.edit().putInt("quality", v).apply()

    /** The terminal's text size, in sp. */
    var textSize: Float
        get() = sp.getFloat("term_text", 12f)
        set(v) = sp.edit().putFloat("term_text", v).apply()

    var guideShown: Boolean
        get() = sp.getBoolean("guide_shown", false)
        set(v) = sp.edit().putBoolean("guide_shown", v).apply()
}

/** A PC the user connected to successfully; kept so remote (non-LAN) PCs are one tap away. */
data class SavedHost(val name: String, val address: String, val port: Int, val pin: String = "")

object SavedHosts {
    private const val KEY = "saved_hosts"

    fun load(context: Context): MutableList<SavedHost> {
        val sp = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)
        val out = mutableListOf<SavedHost>()
        try {
            val arr = org.json.JSONArray(sp.getString(KEY, "[]") ?: "[]")
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                out.add(SavedHost(o.getString("name"), o.getString("address"), o.getInt("port"), o.optString("pin")))
            }
        } catch (_: Exception) {}
        return out
    }

    fun save(context: Context, list: List<SavedHost>) {
        val arr = org.json.JSONArray()
        for (h in list) arr.put(org.json.JSONObject().put("name", h.name).put("address", h.address).put("port", h.port).put("pin", h.pin))
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().putString(KEY, arr.toString()).apply()
    }

    /** Insert or refresh a host (matched by address and port) at the top of the list. */
    fun remember(context: Context, host: SavedHost) {
        val list = load(context)
        val known = list.find { it.address == host.address && it.port == host.port }
        list.remove(known)
        // (Its screen may need no PIN where its terminal does: the one connection doesn't lose it for the other.)
        list.add(0, host.copy(pin = host.pin.ifEmpty { known?.pin.orEmpty() }))
        save(context, list.take(20))
    }

    fun forget(context: Context, host: SavedHost) {
        val list = load(context)
        list.removeAll { it.address == host.address && it.port == host.port }
        save(context, list)
    }
}
