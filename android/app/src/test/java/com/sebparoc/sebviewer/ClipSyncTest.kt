package com.sebparoc.sebviewer

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipSyncTest {
    private val clips = ClipSync(startedAt = 100)

    @Test fun `only what is copied during the session goes over by itself`() {
        assertFalse(clips.isNew(90))
        assertTrue(clips.isNew(110))
        assertTrue(clips.offer("a", 110))
        assertFalse(clips.isNew(110))
    }

    @Test fun `a text the PC already has isn't sent again`() {
        assertTrue(clips.offer("a", 110))
        assertFalse(clips.offer("a", 120))
        clips.received("b", 130)
        assertFalse(clips.isNew(130))
        assertFalse(clips.offer("b", 130))
    }

    // up to 0.8.3 this pasted "b": the app remembered sending "a" and not that "b" had replaced it
    @Test fun `a text sent before is sent again once the PC has another`() {
        assertTrue(clips.offer("a", 110))
        clips.received("b", 120)
        assertTrue(clips.offer("a", 130))
    }

    @Test fun `after a break the PC's clipboard is unknown`() {
        clips.offer("a", 110)
        clips.disconnected()
        assertFalse(clips.isNew(110)) // not by itself: the PC may have something newer
        assertTrue(clips.offer("a", 110)) // but a paste sends it
    }

    @Test fun `a text the host would drop the phone for is held back`() {
        assertTrue(ClipSync.fits("x".repeat(1_000_000)))
        assertFalse(ClipSync.fits("x".repeat(1_000_001)))
        assertFalse(ClipSync.fits("ñ".repeat(500_001)))
        assertFalse(ClipSync.fits("\n".repeat(500_001)))
    }
}
