package com.sebparoc.sebviewer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ModifiersTest {
    private val sent = mutableListOf<String>()
    private val m = Modifiers { name, down -> sent += (if (down) "+" else "-") + name }

    @Test fun `a tap holds for one key`() {
        m.toggle("Control_L")
        m.used()
        m.used()
        assertEquals(listOf("+Control_L", "-Control_L"), sent)
        assertNull(m["Control_L"])
    }

    @Test fun `locked, it stays until it is tapped again`() {
        m.lock("Alt_L")
        m.used()
        assertEquals(Modifiers.Hold.LOCKED, m["Alt_L"])
        m.toggle("Alt_L")
        assertEquals(listOf("+Alt_L", "-Alt_L"), sent)
    }

    @Test fun `two at once go together`() {
        m.toggle("Control_L"); m.toggle("Shift_L"); m.used()
        assertEquals(setOf("-Control_L", "-Shift_L"), sent.drop(2).toSet())
    }

    @Test fun `after a dropped connection nothing is held and nothing is sent`() {
        m.lock("Shift_L"); m.forget()
        assertEquals(listOf("+Shift_L"), sent)
        assertNull(m["Shift_L"])
    }
}
