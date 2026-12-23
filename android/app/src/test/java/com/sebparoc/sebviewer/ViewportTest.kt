package com.sebparoc.sebviewer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ViewportTest {
    private val turned = Viewport().apply { picture(1280, 800); space(2520, 1080, 0, 0.5f, 0.5f) }
    private val upright = Viewport().apply { picture(1280, 800); space(1080, 2520, 0, 0.5f, 0.5f) }

    private fun Viewport.shows(nx: Float, ny: Float, w: Int, h: Int) = toScreenX(nx) in 0f..w.toFloat() && toScreenY(ny) in 0f..h.toFloat()

    @Test fun `the whole picture shows, centred`() {
        assertEquals(1080f / 1280, upright.scale, 1e-4f)
        assertEquals(0f, upright.x, 1e-3f)
        assertEquals((2520 - 675f) / 2, upright.y, 0.5f)
        assertFalse(upright.zoomed)
    }

    @Test fun `the keyboard leaves the picture's size alone and the touched place in sight`() {
        val before = turned.scale
        turned.space(2520, 480, 600, 0.3f, 0.9f)
        assertEquals(before, turned.scale, 1e-4f)
        assertTrue(turned.shows(0.3f, 0.9f, 2520, 480))
        turned.space(2520, 1080, 0, 0.3f, 0.9f)
        assertEquals(before, turned.scale, 1e-4f)
        assertEquals(0f, turned.y, 1e-3f)
    }

    @Test fun `the panel makes the picture fit above it`() {
        turned.space(2520, 780, 0, 0.5f, 0.5f)
        assertEquals(780f / 800, turned.scale, 1e-4f)
    }

    // up to 0.8.3 opening the keyboard threw the zoom away
    @Test fun `a zoom survives the keyboard`() {
        upright.zoomBy(3f, 200f, 1300f)
        val zoom = upright.scale
        upright.space(1080, 1600, 920, 0.8f, 0.9f)
        assertEquals(zoom, upright.scale, 1e-4f)
        assertTrue(upright.shows(0.8f, 0.9f, 1080, 1600))
        upright.space(1080, 2520, 0, 0.8f, 0.9f)
        assertEquals(zoom, upright.scale, 1e-4f)
    }

    @Test fun `turning the phone while typing doesn't shrink the picture`() {
        upright.space(1080, 1600, 920, 0.5f, 0.9f)
        upright.space(2520, 170, 744, 0.5f, 0.9f)
        assertEquals(914f / 800, upright.scale, 1e-4f)
        assertTrue(upright.shows(0.5f, 0.9f, 2520, 170))
    }

    @Test fun `a moment without any room changes nothing`() {
        upright.zoomBy(3f, 200f, 1300f)
        val zoom = upright.scale
        upright.space(1080, 0, 920, 0.5f, 0.5f)
        upright.space(1080, 170, 2350, 0.5f, 0.5f)
        assertEquals(zoom, upright.scale, 1e-4f)
        assertTrue(upright.shows(0.5f, 0.5f, 1080, 170))
    }

    @Test fun `a zoom survives a sharper picture of the same screen`() {
        upright.zoomBy(3f, 200f, 1300f)
        val left = upright.toPictureX(0f)
        val width = upright.toScreenX(1f) - upright.toScreenX(0f)
        upright.picture(1920, 1200)
        assertEquals(width, upright.toScreenX(1f) - upright.toScreenX(0f), 0f)
        assertEquals(left, upright.toPictureX(0f), 0f)
        upright.picture(1080, 1920) // another shape is another screen
        assertFalse(upright.zoomed)
    }

    // the host picks the width by what the connection can carry and rounds the height
    @Test fun `sharper and coarser pictures of one screen move nothing`() {
        for ((w, h) in listOf(1920 to 1080, 1366 to 768, 3440 to 1440, 5286 to 1080, 1080 to 2400)) {
            val sizes = (320..w).map { it to Math.rint(h.toDouble() * it / w).toInt() }
            for (first in listOf(sizes.first(), sizes[sizes.size / 3], sizes.last())) {
                val v = Viewport().apply { picture(first.first, first.second); space(1080, 2520, 0, 0.5f, 0.5f) }
                v.zoomBy(3f, 200f, 1300f)
                val before = listOf(v.toScreenX(0f), v.toScreenY(0f), v.toScreenX(1f), v.toScreenY(1f))
                for ((pw, ph) in sizes) {
                    v.picture(pw, ph)
                    assertEquals("$first, then $pw x $ph", before, listOf(v.toScreenX(0f), v.toScreenY(0f), v.toScreenX(1f), v.toScreenY(1f)))
                }
            }
        }
    }

    @Test fun `another screen is fitted afresh`() {
        for ((w, h) in listOf(1920 to 1080, 1280 to 1024, 800 to 1280)) {
            val v = Viewport().apply { picture(1280, 800); space(1080, 2520, 0, 0.5f, 0.5f) }
            v.zoomBy(3f, 200f, 1300f)
            v.picture(w, h)
            assertFalse(v.zoomed)
            assertEquals(1080f, v.toScreenX(1f) - v.toScreenX(0f), 0.01f)
        }
    }

    @Test fun `a zoom stays within one and eight times and within the picture`() {
        upright.zoomBy(100f, 500f, 1200f)
        assertEquals(8 * 1080f / 1280, upright.scale, 1e-3f)
        upright.panBy(1e6f, 1e6f)
        assertEquals(0f, upright.toPictureX(0f), 1e-4f)
        assertEquals(0f, upright.toPictureY(0f), 1e-4f)
        upright.zoomBy(0.0001f, 500f, 1200f)
        assertFalse(upright.zoomed)
    }

    @Test fun `a touch and its place on the picture are each other's inverse`() {
        upright.zoomBy(2.5f, 700f, 1100f)
        assertEquals(400f, upright.toScreenX(upright.toPictureX(400f)), 0.01f)
        assertEquals(1000f, upright.toScreenY(upright.toPictureY(1000f)), 0.01f)
    }
}
