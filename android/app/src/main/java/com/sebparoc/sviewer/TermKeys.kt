package com.sebparoc.sviewer

import org.json.JSONObject

/** The messages of the terminal section that say what the user did (PROTOCOL.md, "The terminal"). */
object TermKeys {
    const val SHIFT = 1
    const val ALT = 2
    const val CTRL = 4

    fun message(what: String) = JSONObject().put("t", "term").put("do", what)

    fun text(what: String, text: String): JSONObject = message(what).put("text", text)

    /** [name] as [Keys] and the panel have it (X11's), or one character. */
    fun key(name: String, mods: Int = 0): JSONObject = message("key").put("key", NAMES[name] ?: name).put("mods", mods)

    /** What the panel's Ctrl, Alt and Shift add up to. */
    fun held(modifiers: Modifiers): Int =
        listOf("Shift_L" to SHIFT, "Alt_L" to ALT, "Control_L" to CTRL).sumOf { (name, bit) -> if (modifiers[name] != null) bit else 0 }

    /** S-term has the names of egui. */
    private val NAMES = mapOf(
        "Return" to "Enter", "BackSpace" to "Backspace", "space" to "Space",
        "Up" to "ArrowUp", "Down" to "ArrowDown", "Left" to "ArrowLeft", "Right" to "ArrowRight",
        "Page_Up" to "PageUp", "Page_Down" to "PageDown",
    )

    /** One character as the user sees it, which with Ctrl or Alt is a key. */
    fun isOne(text: String) = text.isNotEmpty() && text.codePointCount(0, text.length) == 1
}
