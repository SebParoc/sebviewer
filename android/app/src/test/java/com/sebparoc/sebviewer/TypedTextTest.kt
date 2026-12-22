package com.sebparoc.sebviewer

import com.sebparoc.sebviewer.KeyOut.Key
import com.sebparoc.sebviewer.KeyOut.Text
import org.junit.Assert.assertEquals
import org.junit.Test

class TypedTextTest {
    private fun typed(old: String, new: String, after: String = "") =
        keystrokes(old, new, after) { it.codePointCount(0, it.length) }

    @Test fun `a glided word is one text`() = assertEquals(listOf(Text("hello ")), typed("", "hello "))

    @Test fun `an autocorrection takes back only what changed`() =
        assertEquals(listOf(Key("BackSpace"), Key("BackSpace"), Text("he")), typed("teh", "the"))

    // up to 0.8.3 this was two Backspaces, and the character before the emoji went too
    @Test fun `an emoji is one Backspace`() = assertEquals(listOf(Key("BackSpace")), typed("😀", ""))

    @Test fun `one emoji for another is never split in half`() =
        assertEquals(listOf(Key("BackSpace"), Text("😁")), typed("😀", "😁"))

    @Test fun `a new line is Enter`() = assertEquals(listOf(Text("a"), Key("Return"), Text("b")), typed("", "a\nb"))

    @Test fun `a change in the middle goes there and back`() =
        assertEquals(listOf(Key("Left"), Key("BackSpace"), Text("o"), Key("Right")), typed("a", "o", after = "😀"))

    @Test fun `nothing changed, nothing typed`() = assertEquals(emptyList<KeyOut>(), typed("abc", "abc", "d"))
}
