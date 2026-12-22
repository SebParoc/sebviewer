package com.sebparoc.sebviewer

import android.view.KeyCharacterMap
import android.view.KeyEvent

/** What a hardware key means for the PC. */
sealed interface KeyOut {
    /** [down] null is a whole press. */
    data class Key(val name: String, val down: Boolean? = null) : KeyOut
    data class Text(val text: String) : KeyOut
}

/**
 * Turns a Bluetooth or USB keyboard's keys into keys and text for the PC.
 *
 * The phone's layout decides the characters, so the right Alt is AltGr when it makes one (@ on a
 * Spanish keyboard) and a plain Alt when it doesn't (Alt+Tab), and an accent key waits for its letter.
 *
 * [combine] is [KeyCharacterMap.getDeadChar]: an accent and a letter to one character, or 0.
 */
class HardwareKeys(private val combine: (Int, Int) -> Int = KeyCharacterMap::getDeadChar) {
    data class Press(
        val code: Int,
        val down: Boolean,
        val repeat: Int = 0,
        /** The character with the modifiers held, as [KeyEvent.getUnicodeChar] gives it. */
        val char: Int = 0,
        /** The key's own label, for shortcuts. */
        val label: Char = 0.toChar(),
        val meta: Int = 0,
    )

    private var accent = 0
    private var altGr = false
    private var altGrIsAlt = false

    fun reset() {
        accent = 0; altGr = false; altGrIsAlt = false
    }

    /** The keys and text for [p], or null when it isn't for the PC. */
    fun translate(p: Press): List<KeyOut>? {
        if (p.code == KeyEvent.KEYCODE_ALT_RIGHT) return rightAlt(p)
        val special = Keys.special(p.code)
        if (special != null && Keys.isModifier(p.code)) {
            return if (p.repeat > 0) emptyList() else listOf(KeyOut.Key(special, p.down))
        }
        if (!p.down) return if (special != null || p.char != 0 || p.label.code != 0) emptyList() else null
        if (p.code == KeyEvent.KEYCODE_SPACE && accent != 0) return listOf(KeyOut.Text(takeAccent()))
        if (special != null) {
            accent = 0
            return asAlt() + KeyOut.Key(special)
        }
        val shortcut = p.meta and (KeyEvent.META_CTRL_ON or KeyEvent.META_META_ON or KeyEvent.META_ALT_LEFT_ON) != 0
        if (shortcut || (altGr && p.char == 0)) {
            if (p.label.code == 0) return null
            accent = 0
            return asAlt(onlyIf = !shortcut) + KeyOut.Key(p.label.lowercaseChar().toString())
        }
        if (p.char == 0) return null
        if (p.char and KeyCharacterMap.COMBINING_ACCENT != 0) {
            // the same accent twice, or another one: the first is typed as it is
            if (accent != 0) return listOf(KeyOut.Text(takeAccent()))
            accent = p.char and KeyCharacterMap.COMBINING_ACCENT_MASK
            return emptyList()
        }
        if (accent == 0) return listOf(KeyOut.Text(text(p.char)))
        val both = combine(accent, p.char)
        val mark = takeAccent()
        return listOf(KeyOut.Text(if (both != 0) text(both) else mark + text(p.char)))
    }

    /** Nothing is sent for the right Alt until a key shows which of its two jobs it is doing. */
    private fun rightAlt(p: Press): List<KeyOut> {
        if (p.down) {
            altGr = true
            return emptyList()
        }
        altGr = false
        if (!altGrIsAlt) return emptyList()
        altGrIsAlt = false
        return listOf(KeyOut.Key(ALT, false))
    }

    private fun asAlt(onlyIf: Boolean = true): List<KeyOut> {
        if (!onlyIf || !altGr || altGrIsAlt) return emptyList()
        altGrIsAlt = true
        return listOf(KeyOut.Key(ALT, true))
    }

    private fun takeAccent(): String = text(accent).also { accent = 0 }

    private fun text(codePoint: Int) = String(Character.toChars(codePoint))

    private companion object {
        const val ALT = "Alt_L"
    }
}
