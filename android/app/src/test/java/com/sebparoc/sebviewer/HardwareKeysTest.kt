package com.sebparoc.sebviewer

import android.view.KeyCharacterMap
import android.view.KeyEvent
import com.sebparoc.sebviewer.KeyOut.Key
import com.sebparoc.sebviewer.KeyOut.Text
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HardwareKeysTest {
    private val acute = '´'.code
    private val keys = HardwareKeys { accent, letter -> if (accent == acute && letter == 'e'.code) 'é'.code else 0 }

    private fun down(code: Int, char: Int = 0, label: Char = 0.toChar(), meta: Int = 0, repeat: Int = 0) =
        keys.translate(HardwareKeys.Press(code, true, repeat, char, label, meta))

    private fun up(code: Int, char: Int = 0) = keys.translate(HardwareKeys.Press(code, false, char = char))
    private fun type(c: Char) = down(KeyEvent.KEYCODE_E, c.code, c.uppercaseChar())
    private fun accent() = down(KeyEvent.KEYCODE_APOSTROPHE, acute or KeyCharacterMap.COMBINING_ACCENT)

    @Test fun `an accent waits for its letter`() {
        assertEquals(emptyList<KeyOut>(), accent())
        assertEquals(listOf(Text("é")), type('e'))
        assertEquals(listOf(Text("e")), type('e'))
    }

    @Test fun `an accent that doesn't fit the letter is typed before it`() {
        accent()
        assertEquals(listOf(Text("´x")), type('x'))
    }

    @Test fun `an accent and a space, or the accent twice, is the accent itself`() {
        accent()
        assertEquals(listOf(Text("´")), down(KeyEvent.KEYCODE_SPACE, ' '.code))
        accent()
        assertEquals(listOf(Text("´")), accent())
        assertEquals(listOf(Text("e")), type('e'))
    }

    @Test fun `AltGr types its character with no Alt held on the PC`() {
        val altGr = KeyEvent.META_ALT_ON or KeyEvent.META_ALT_RIGHT_ON
        assertEquals(emptyList<KeyOut>(), down(KeyEvent.KEYCODE_ALT_RIGHT))
        assertEquals(listOf(Text("@")), down(KeyEvent.KEYCODE_2, '@'.code, '2', altGr))
        assertEquals(emptyList<KeyOut>(), up(KeyEvent.KEYCODE_ALT_RIGHT))
    }

    @Test fun `the right Alt is Alt for a key without a third character`() {
        down(KeyEvent.KEYCODE_ALT_RIGHT)
        assertEquals(listOf(Key("Alt_L", true), Key("Tab")), down(KeyEvent.KEYCODE_TAB))
        assertEquals(listOf(Key("Tab")), down(KeyEvent.KEYCODE_TAB))
        assertEquals(listOf(Key("Alt_L", false)), up(KeyEvent.KEYCODE_ALT_RIGHT))
        assertEquals(emptyList<KeyOut>(), up(KeyEvent.KEYCODE_ALT_RIGHT))
    }

    @Test fun `shortcuts send the key and hold the modifier`() {
        assertEquals(listOf(Key("Control_L", true)), down(KeyEvent.KEYCODE_CTRL_LEFT))
        assertEquals(emptyList<KeyOut>(), down(KeyEvent.KEYCODE_CTRL_LEFT, repeat = 1))
        assertEquals(listOf(Key("c")), down(KeyEvent.KEYCODE_C, 0, 'C', KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON))
        assertEquals(listOf(Key("Control_L", false)), up(KeyEvent.KEYCODE_CTRL_LEFT))
    }

    @Test fun `a held key repeats`() {
        assertEquals(listOf(Key("Left")), down(KeyEvent.KEYCODE_DPAD_LEFT, repeat = 3))
        assertEquals(listOf(Text("a")), down(KeyEvent.KEYCODE_A, 'a'.code, 'A', repeat = 3))
    }

    @Test fun `keys the PC has no use for stay with the phone`() {
        assertNull(down(KeyEvent.KEYCODE_CAMERA))
        assertNull(up(KeyEvent.KEYCODE_CAMERA))
    }
}
