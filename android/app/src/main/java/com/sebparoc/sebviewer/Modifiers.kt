package com.sebparoc.sebviewer

import androidx.compose.runtime.mutableStateMapOf

/**
 * The panel's Ctrl, Alt, Shift and Win. A tap holds one for the next key or click, holding it down
 * locks it until it is tapped again. [press] tells the PC.
 */
class Modifiers(private val press: (name: String, down: Boolean) -> Unit) {
    enum class Hold { ONCE, LOCKED }

    private val held = mutableStateMapOf<String, Hold>()

    operator fun get(name: String): Hold? = held[name]

    fun toggle(name: String) {
        if (held.remove(name) != null) press(name, false)
        else {
            held[name] = Hold.ONCE
            press(name, true)
        }
    }

    fun lock(name: String) {
        if (held.put(name, Hold.LOCKED) == null) press(name, true)
    }

    /** A key or a click used them. */
    fun used() {
        for (name in held.filterValues { it == Hold.ONCE }.keys) {
            held.remove(name)
            press(name, false)
        }
    }

    /** The connection is gone, and the host let go of them itself. */
    fun forget() = held.clear()
}
