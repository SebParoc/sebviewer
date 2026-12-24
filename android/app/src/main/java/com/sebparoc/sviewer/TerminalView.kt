package com.sebparoc.sviewer

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.os.SystemClock
import android.view.ActionMode
import android.view.GestureDetector
import android.view.HapticFeedbackConstants
import android.view.Menu as BarMenu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.OverScroller
import androidx.core.content.res.ResourcesCompat
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

/**
 * The text of a pane, drawn on the phone: scrolled with a finger like any text, enlarged with two, selected by holding.
 *
 * It shows [doc] by the number of its lines. Unless the user scrolled up it follows the last line that has something, so
 * that with the keyboard open the prompt is right above it.
 */
class TerminalView(context: Context) : View(context) {
    interface Listener {
        /** So many columns and rows have room, once that has settled. */
        fun onRoom(cols: Int, rows: Int)
        /** These lines are looked at and aren't here. */
        fun onMissing(lines: LongRange)
        /** For a program that takes the wheel: lines up, or down below 0, at a place on the screen. */
        fun onWheel(lines: Int, col: Int, row: Int)
        fun onTap(col: Int, row: Int)
        /** A tap that nothing on the PC wants. */
        fun onTouched()
        fun onLink(url: String)
        fun onCopy(text: String)
        fun onTextSize(sp: Float)
        /** Whether the user looks at something above the end. */
        fun onAway(away: Boolean)
    }

    /** The colours: ground, text, cursor, the palette's 16, and what selects. */
    class Look(val ground: Int, val ink: Int, val cursor: Int, val palette: IntArray, val accent: Int)

    var listener: Listener? = null
    var doc = Doc(); private set
    var look = Look(Color.BLACK, Color.WHITE, Color.WHITE, IntArray(16) { Color.WHITE }, Color.WHITE)
        set(v) { field = v; invalidate() }

    /** The text's size, in sp. */
    var textSize = 12f
        set(v) {
            field = v.coerceIn(MIN_SP, MAX_SP)
            measureCells()
            invalidate()
        }

    /** The height there is for the pane while no keyboard and no question takes some: the rows are counted by it. */
    var fullHeight = 0
        set(v) { if (field != v) { field = v; room() } }

    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
        typeface = ResourcesCompat.getFont(context, R.font.jetbrains_mono)
        fontFeatureSettings = "'calt' 0, 'liga' 0" // each character in its cell
    }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val density = resources.displayMetrics.density
    private val pad = (8 * density).roundToInt()
    private var cellW = 1
    private var cellH = 1
    private var baseline = 0f
    private var narrow = 1f

    /** Where the user scrolled to: the view's upper edge, in pixels from line 0. Null follows the end. */
    private var at: Long? = null
        set(v) {
            if ((field == null) != (v == null)) post { listener?.onAway(at != null) }
            field = v
        }

    private val scroller = OverScroller(context)
    private var flung = 0
    private var wheel = 0f
    private var finger = 0f to 0f
    private var from: Spot? = null
    private var to: Spot? = null
    /** Which end of the selection the finger has: [to], or [from]. */
    private var moving: Boolean? = null
    private var bar: ActionMode? = null
    private var told = 0 to 0

    init {
        isFocusable = false
        measureCells()
    }

    // ------------------------------------------------------------------ the text
    fun show(doc: Doc) {
        this.doc = doc
        changed(true)
    }

    /** [doc] has something new. [other]: it is another text than before. */
    fun changed(other: Boolean) {
        if (other) {
            at = null
            scroller.forceFinished(true)
            select(null, null)
        } else at?.let { at = it.coerceAtLeast(head()) }
        invalidate()
    }

    fun toEnd() {
        scroller.forceFinished(true)
        at = null
        invalidate()
    }

    private fun measureCells() {
        paint.textSize = textSize * resources.displayMetrics.scaledDensity
        paint.textScaleX = 1f
        val w = paint.measureText("M")
        // whole pixels: lines and blocks that are made of characters have no gaps
        cellW = w.roundToInt().coerceAtLeast(1)
        narrow = cellW / w
        val m = paint.fontMetrics
        cellH = ceil(m.descent - m.ascent).toInt()
        baseline = -m.ascent
        room()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) = room()

    private val tellRoom = Runnable {
        val now = (width - 2 * pad) / cellW to fullHeight / cellH
        if (now == told || now.first < 1 || now.second < 1) return@Runnable
        told = now
        listener?.onRoom(now.first, now.second)
    }

    /** Tells how much fits; not while a finger or a turning phone is still at it. */
    private fun room() {
        removeCallbacks(tellRoom)
        if (width > 0 && fullHeight > 0 && !pinch.isInProgress) postDelayed(tellRoom, if (told.first == 0) 0 else 150)
    }

    /** The upper edge of the first line, in pixels from line 0. */
    private fun head() = (if (doc.alt) doc.top else doc.first) * cellH

    /** Where the view is while it follows the end. */
    private fun tail(): Long {
        val low = doc.end * cellH - height
        val c = doc.cursor
        val high = when {
            // a full screen under the keyboard: the part with the cursor
            doc.alt && c != null && c.line * cellH < low -> c.line * cellH - height / 3
            else -> low
        }
        return maxOf(high, head())
    }

    private fun top(): Long = at ?: tail()

    // ------------------------------------------------------------------ drawing
    override fun onDraw(canvas: Canvas) {
        canvas.drawColor(look.ground)
        if (doc.empty) return
        val top = top()
        val (a, b) = maxOf(top / cellH, head() / cellH) to minOf((top + height) / cellH, doc.end - 1)
        for (n in a..b) doc[n]?.let { drawLine(canvas, it, (n * cellH - top).toFloat()) }
        doc.cursor?.takeIf { it.line in a..b }?.let { drawCursor(canvas, it, (it.line * cellH - top).toFloat()) }
        drawSelection(canvas, top)
        if (at != null) drawPlace(canvas, top)
        // (Some more than is seen, so that they are there when the finger gets to them.)
        doc.missing(a - height / cellH, b, SystemClock.uptimeMillis())?.let { listener?.onMissing(it); postInvalidateDelayed(2100) }
    }

    private fun color(c: Int, plain: Int): Int = when {
        c < 0 -> plain
        c >= Run.RGB -> c and 0xFFFFFF or (0xFF shl 24)
        c < 16 -> look.palette[c]
        c < 232 -> (c - 16).let { Color.rgb(level(it / 36), level(it / 6 % 6), level(it % 6)) }
        else -> (8 + (c - 232) * 10).let { Color.rgb(it, it, it) }
    }

    private fun level(v: Int) = if (v == 0) 0 else 55 + v * 40

    private fun drawLine(canvas: Canvas, line: Line, y: Float) {
        // the grounds first: a character may stand out of its cell
        var x = pad
        for (r in line.runs) {
            val inverse = r.style and Run.INVERSE != 0
            if (r.bg >= 0 || inverse) {
                fill.color = if (inverse) color(r.fg, look.ink) else color(r.bg, look.ground)
                canvas.drawRect(x.toFloat(), y, (x + r.cells * cellW).toFloat(), y + cellH, fill)
            }
            x += r.cells * cellW
        }
        x = pad
        for (r in line.runs) {
            drawRun(canvas, r, x.toFloat(), y)
            x += r.cells * cellW
        }
    }

    private fun drawRun(canvas: Canvas, r: Run, x: Float, y: Float, ink: Int? = null) {
        val inverse = r.style and Run.INVERSE != 0
        val ground = if (inverse) color(r.fg, look.ink) else color(r.bg, look.ground)
        var c = ink ?: if (inverse) color(r.bg, look.ground) else color(r.fg, look.ink)
        if (r.style and Run.FAINT != 0) c = between(c, ground, 0.4f)
        paint.color = c
        paint.isFakeBoldText = r.style and Run.BOLD != 0
        paint.textSkewX = if (r.style and Run.ITALIC != 0) -0.2f else 0f
        paint.textScaleX = narrow
        val base = y + baseline
        when {
            r.text.isBlank() -> {}
            r.even && r.text.all { it in ' '..'~' } -> canvas.drawText(r.text, x, base, paint)
            // what the font lacks comes from another one, in a width of its own: each goes to its place
            r.even -> {
                var (i, n) = 0 to 0
                while (i < r.text.length) {
                    val next = r.text.offsetByCodePoints(i, 1)
                    drawOne(canvas, r.text.substring(i, next), x + n++ * cellW, y, cellW)
                    i = next
                }
            }
            else -> drawOne(canvas, r.text, x, y, r.cells * cellW)
        }
        val w = r.cells * cellW
        if (r.style and Run.UNDERLINE != 0) canvas.drawRect(x, base + density * 1.5f, x + w, base + density * 2.5f, paint)
        if (r.style and Run.STRUCK != 0) canvas.drawRect(x, y + cellH * 0.55f, x + w, y + cellH * 0.55f + density, paint)
    }

    private fun drawOne(canvas: Canvas, s: String, x: Float, y: Float, room: Int) {
        val c = s.codePointAt(0)
        if (c == ' '.code || drawBlock(canvas, c, x, y)) return
        // signs that Android has as a picture and as a character: a terminal means the character
        val one = PICTURES[c] ?: if (room == cellW && s.length == 1 && c in 0x2300..0x2BFF) s + "\uFE0E" else s
        paint.textScaleX = narrow
        val w = paint.measureText(one)
        if (w > room * 1.02f) paint.textScaleX = narrow * room / w
        canvas.drawText(one, if (w < room) x + (room - w) / 2 else x, y + baseline, paint)
        paint.textScaleX = narrow
    }

    /** The parts of a cell that bars and pictures are made of, drawn so that they touch. */
    private fun drawBlock(canvas: Canvas, c: Int, x: Float, y: Float): Boolean {
        val (w, h) = cellW.toFloat() to cellH.toFloat()
        fun part(l: Float, t: Float, r: Float, b: Float) = canvas.drawRect(x + w * l, y + h * t, x + w * r, y + h * b, paint)
        paint.isAntiAlias = false
        when (c) {
            0x2580 -> part(0f, 0f, 1f, .5f)
            in 0x2581..0x2588 -> part(0f, 1 - (c - 0x2580) / 8f, 1f, 1f)
            in 0x2589..0x258F -> part(0f, 0f, (0x2590 - c) / 8f, 1f)
            0x2590 -> part(.5f, 0f, 1f, 1f)
            0x2594 -> part(0f, 0f, 1f, .125f)
            0x2595 -> part(.875f, 0f, 1f, 1f)
            in 0x2596..0x259F -> {
                // upper left, upper right, lower left, lower right
                val q = intArrayOf(4, 8, 1, 13, 9, 7, 11, 2, 6, 14)[c - 0x2596]
                if (q and 1 != 0) part(0f, 0f, .5f, .5f)
                if (q and 2 != 0) part(.5f, 0f, 1f, .5f)
                if (q and 4 != 0) part(0f, .5f, .5f, 1f)
                if (q and 8 != 0) part(.5f, .5f, 1f, 1f)
            }
            else -> { paint.isAntiAlias = true; return false }
        }
        paint.isAntiAlias = true
        return true
    }

    private fun between(a: Int, b: Int, k: Float): Int {
        fun mix(x: Int, y: Int) = (x + (y - x) * k).roundToInt()
        return Color.rgb(mix(Color.red(a), Color.red(b)), mix(Color.green(a), Color.green(b)), mix(Color.blue(a), Color.blue(b)))
    }

    private fun drawCursor(canvas: Canvas, c: Cursor, y: Float) {
        val x = (pad + c.cell * cellW).toFloat()
        fill.color = look.cursor
        when (c.shape) {
            "block" -> {
                val under = doc[c.line]?.text(c.cell, c.cell + 1).orEmpty()
                canvas.drawRect(x, y, x + cellW, y + cellH, fill)
                if (under.isNotBlank()) drawRun(canvas, Run(under), x, y, look.ground)
            }
            "line" -> canvas.drawRect(x, y + cellH - 2 * density, x + cellW, y + cellH, fill)
            else -> canvas.drawRect(x, y, x + 2 * density, y + cellH, fill)
        }
    }

    /** Where in the whole text this is, at the right edge. */
    private fun drawPlace(canvas: Canvas, top: Long) {
        val all = (doc.end * cellH - head()).toFloat()
        if (all <= height) return
        val h = maxOf(height * height / all, 32 * density)
        val y = (top - head()) / (all - height) * (height - h)
        fill.color = look.ink and 0xFFFFFF or (0x60 shl 24)
        canvas.drawRoundRect(width - 5 * density, y, width - 2 * density, y + h, 2 * density, 2 * density, fill)
    }

    // ------------------------------------------------------------------ selecting
    private fun ends(): Pair<Spot, Spot>? {
        val (a, b) = (from ?: return null) to (to ?: return null)
        return if (a <= b) a to b else b to a
    }

    private fun drawSelection(canvas: Canvas, top: Long) {
        val (a, b) = ends() ?: return
        fill.color = look.accent and 0xFFFFFF or (0x55 shl 24)
        for (n in maxOf(a.line, top / cellH)..minOf(b.line, (top + height) / cellH)) {
            val x0 = if (n == a.line) a.cell else 0
            val x1 = if (n == b.line) b.cell else doc.cols
            val y = (n * cellH - top).toFloat()
            canvas.drawRect((pad + x0 * cellW).toFloat(), y, (pad + x1 * cellW).toFloat(), y + cellH, fill)
        }
        fill.color = look.accent
        for (s in listOf(a, b)) knob(s, top).let { (x, y) ->
            canvas.drawRect(x - density, y - cellH - KNOB * density, x + density, y, fill)
            canvas.drawCircle(x, y, KNOB * density, fill)
        }
    }

    /** The centre of the handle at an end of the selection. */
    private fun knob(s: Spot, top: Long) = (pad + s.cell * cellW).toFloat() to ((s.line + 1) * cellH - top) + KNOB * density

    private fun select(a: Spot?, b: Spot?) {
        from = a; to = b
        if (a == null || b == null) {
            moving = null
            bar?.finish()
            bar = null
        }
        invalidate()
    }

    private fun spot(x: Float, y: Float, near: Boolean = false): Spot {
        val n = ((top() + y.toLong()) / cellH).coerceIn(head() / cellH, maxOf(doc.end - 1, head() / cellH))
        val c = (x - pad) / cellW
        return Spot(n, (if (near) c.roundToInt() else c.toInt()).coerceIn(0, doc.cols))
    }

    private fun showBar() {
        bar?.let { it.invalidateContentRect(); return }
        bar = startActionMode(object : ActionMode.Callback2() {
            override fun onCreateActionMode(mode: ActionMode, menu: BarMenu): Boolean {
                menu.add(0, 1, 0, android.R.string.copy).setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
                return true
            }

            override fun onPrepareActionMode(mode: ActionMode, menu: BarMenu) = false

            override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
                selected()?.let { listener?.onCopy(it) }
                select(null, null)
                return true
            }

            override fun onDestroyActionMode(mode: ActionMode) {
                bar = null
                select(null, null)
            }

            override fun onGetContentRect(mode: ActionMode, view: View, out: Rect) {
                val (a, b) = ends() ?: return super.onGetContentRect(mode, view, out)
                val top = top()
                out.set(0, ((a.line * cellH - top).toInt()).coerceIn(0, height), width, (((b.line + 1) * cellH - top).toInt() + (2 * KNOB * density).toInt()).coerceIn(0, height))
            }
        }, ActionMode.TYPE_FLOATING)
    }

    /** The selected text, or null. */
    fun selected(): String? = ends()?.let { (a, b) -> doc.text(a, b).trimEnd() }?.takeIf { it.isNotEmpty() }

    // ------------------------------------------------------------------ fingers
    private val pinch = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean {
            // in half sizes; what is left over counts for the next
            val size = (textSize * d.scaleFactor * 2).roundToInt() / 2f
            if (size == textSize) return false
            val was = cellH
            textSize = size
            at = at?.let { it / was * cellH }
            return true
        }

        override fun onScaleEnd(d: ScaleGestureDetector) {
            listener?.onTextSize(textSize)
            post(::room)
        }
    }).apply { isQuickScaleEnabled = false }

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean {
            scroller.forceFinished(true)
            wheel = 0f
            finger = e.x to e.y
            return true
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            if (from != null) return true.also { select(null, null) }
            if (doc.empty) return true
            val s = spot(e.x, e.y)
            val url = doc.link(s)
            when {
                url != null -> listener?.onLink(url)
                doc.tap && s.line >= doc.top -> listener?.onTap(minOf(s.cell, doc.cols - 1), (s.line - doc.top).toInt())
                else -> listener?.onTouched()
            }
            performClick()
            return true
        }

        override fun onLongPress(e: MotionEvent) {
            if (doc.empty || pinch.isInProgress) return
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            val (a, b) = doc.word(spot(e.x, e.y))
            bar?.finish()
            select(a, b)
            moving = true
        }

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, dx: Float, dy: Float): Boolean {
            if (!pinch.isInProgress && e2.pointerCount == 1) scroll(dy)
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, vx: Float, vy: Float): Boolean {
            if (pinch.isInProgress || abs(vy) < abs(vx)) return true
            flung = 0
            scroller.fling(0, 0, 0, -vy.toInt(), 0, 0, Int.MIN_VALUE, Int.MAX_VALUE)
            postOnAnimation(goesOn)
            return true
        }
    })

    /** The text goes on after the finger. (Compose doesn't call `computeScroll` for a view it holds.) */
    private val goesOn = object : Runnable {
        override fun run() {
            if (!scroller.computeScrollOffset()) return
            val y = scroller.currY
            if (!scroll((y - flung).toFloat())) scroller.forceFinished(true)
            flung = y
            postOnAnimation(this)
        }
    }

    /** Moves on by [dy] pixels, down when positive; false at an end. */
    private fun scroll(dy: Float): Boolean {
        if (doc.wheel) {
            wheel -= dy
            // a program with the mouse goes on by some lines for each notch, one with arrows by one
            val notch = cellH * if (doc.tap) 2.5f else 1f
            val lines = (wheel / notch).toInt()
            if (lines != 0) {
                wheel -= lines * notch
                val row = ((top() + finger.second.toLong()) / cellH - doc.top).coerceIn(0, doc.rows - 1L).toInt()
                listener?.onWheel(lines, ((finger.first - pad) / cellW).toInt().coerceIn(0, doc.cols - 1), row)
            }
            return true
        }
        val (head, tail) = head() to tail()
        val y = top() + dy.roundToInt()
        at = if (y >= tail) null else maxOf(y, head)
        bar?.invalidateContentRect()
        invalidate()
        return y in (head + 1) until tail
    }

    @SuppressLint("ClickableViewAccessibility") // onSingleTapUp calls performClick
    override fun onTouchEvent(e: MotionEvent): Boolean {
        val held = ends()
        if (held != null) when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val near = listOf(held.first, held.second).map { s -> knob(s, top()).let { (x, y) -> maxOf(abs(e.x - x), abs(e.y - y)) } }
                val i = near.indexOf(near.min())
                if (near[i] < 28 * density) {
                    from = held.first; to = held.second
                    moving = i == 1
                    return true
                }
            }
            MotionEvent.ACTION_MOVE -> moving?.let { last ->
                // (above the finger, where it can be seen)
                val s = spot(e.x, e.y - KNOB * density * 2, near = true)
                if (last) { if (s != from) to = s } else if (s != to) from = s
                invalidate()
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (moving != null) {
                moving = null
                gestures.onTouchEvent(MotionEvent.obtain(e).apply { action = MotionEvent.ACTION_CANCEL })
                showBar()
                return true
            }
        }
        pinch.onTouchEvent(e)
        gestures.onTouchEvent(e)
        return true
    }

    override fun performClick(): Boolean = super.performClick()

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.text = doc.aloud()
    }

    companion object {
        const val MIN_SP = 6f
        const val MAX_SP = 28f
        private const val KNOB = 7f
        /** Signs that Android has only as a picture, and what looks like them. Claude Code begins what it says with the first. */
        private val PICTURES = mapOf(0x23FA to "●", 0x23F9 to "■", 0x23F8 to "‖", 0x23E9 to "»", 0x23EA to "«")
    }
}
