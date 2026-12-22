package com.sebparoc.sebviewer

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/** Where the PC's picture lies on the phone's screen: how large, and which part of it shows. */
class Viewport {
    var scale = 1f; private set
    var x = 0f; private set
    var y = 0f; private set
    private var width = 0
    private var height = 0
    private var room = 0
    private var picW = 0
    private var picH = 0
    private var fit = 1f

    /** Zoomed in by hand: a change of the space around it leaves the zoom alone. */
    val zoomed get() = byHand && scale > fit * 1.001f
    private var byHand = false

    private val ready get() = picW > 0 && picH > 0 && width > 0 && height > 0

    fun fit() {
        if (!ready) return
        byHand = false
        scale = fit
        clamp()
    }

    /** The picture has a new size. The same screen, sent sharper or coarser, stays where it is. */
    fun picture(w: Int, h: Int) {
        if (w == picW && h == picH) return
        val sameShape = picW > 0 && abs(w.toFloat() / h - picW.toFloat() / picH) < 0.01f
        val k = if (sameShape) picW.toFloat() / w else 1f
        picW = w; picH = h
        if (!ready) return
        fit = wholePicture()
        if (sameShape && zoomed(scale * k)) {
            scale *= k
            clamp()
        } else fit()
    }

    private fun wholePicture() = min(width.toFloat() / picW, room.toFloat() / picH)

    private fun zoomed(s: Float) = s > fit * 1.001f

    /**
     * The space for the picture changed. The [keyboard]'s height counts as room when it comes to size:
     * shrinking the picture above it would make the text being typed too small to read. The picture
     * moves instead, so that the last place touched, at [nx], [ny], stays in sight.
     */
    fun space(w: Int, h: Int, keyboard: Int, nx: Float, ny: Float) {
        if (w <= 0 || h <= 0) return // no room for a moment, while the keyboard and the panel make way
        val turned = width != 0 && w != width
        val zoom = scale / fit
        val keep = ready && zoomed
        width = w; height = h; room = h + keyboard
        if (!ready) return
        fit = wholePicture()
        if (keep) {
            if (turned) scale = fit * zoom
            clamp()
        } else fit()
        reveal(nx, ny)
    }

    fun zoomBy(factor: Float, focusX: Float, focusY: Float) {
        if (!ready) return
        val next = (scale * factor).coerceIn(fit, fit * MAX_ZOOM)
        x = focusX - (focusX - x) * next / scale
        y = focusY - (focusY - y) * next / scale
        scale = next
        byHand = true
        clamp()
    }

    fun panBy(dx: Float, dy: Float) {
        x += dx; y += dy
        clamp()
    }

    /** Moves the picture as little as needed for the point to show, away from the edges. */
    fun reveal(nx: Float, ny: Float) {
        if (!ready) return
        val mx = width * EDGE
        val my = height * EDGE
        val px = x + nx * picW * scale
        val py = y + ny * picH * scale
        x += max(0f, mx - px) - max(0f, px - (width - mx))
        y += max(0f, my - py) - max(0f, py - (height - my))
        clamp()
    }

    fun toPictureX(px: Float) = ((px - x) / (scale * max(1, picW))).coerceIn(0f, 1f)
    fun toPictureY(py: Float) = ((py - y) / (scale * max(1, picH))).coerceIn(0f, 1f)
    fun toScreenX(nx: Float) = x + nx * picW * scale
    fun toScreenY(ny: Float) = y + ny * picH * scale

    /** A distance on the phone's screen as a part of the picture's width or height. */
    fun partX(d: Float) = d / (scale * max(1, picW))
    fun partY(d: Float) = d / (scale * max(1, picH))

    private fun clamp() {
        scale = scale.coerceIn(fit, fit * MAX_ZOOM)
        val w = picW * scale
        val h = picH * scale
        x = if (w <= width) (width - w) / 2f else x.coerceIn(width - w, 0f)
        y = if (h <= height) (height - h) / 2f else y.coerceIn(height - h, 0f)
    }

    private companion object {
        const val MAX_ZOOM = 8f
        const val EDGE = 0.15f
    }
}
