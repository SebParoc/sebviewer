package com.sebparoc.sebviewer

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.os.SystemClock
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import kotlin.math.abs
import kotlin.math.hypot

/**
 * Draws the remote screen and turns touch gestures into pointer events.
 *
 * Gestures:
 *  - tap: left click            - long press: right click
 *  - 1 finger drag: move pointer (or press-drag in drag mode, relative in trackpad mode)
 *  - 2 fingers drag: scroll     - 2 finger tap: right click
 *  - pinch: zoom                - 3 fingers drag: pan the zoomed view
 *
 * In drag mode the button goes down once the finger moves or stays, not when it lands: it may be the
 * first of two that scroll.
 *
 * A connected mouse drives the PC pointer directly (see [onMouse]).
 */
class RemoteScreenView @JvmOverloads constructor(
    context: Context, attrs: AttributeSet? = null,
) : View(context, attrs) {

    interface InputListener {
        fun onMove(nx: Float, ny: Float)
        fun onClick(button: Int, nx: Float, ny: Float)
        fun onButton(button: Int, down: Boolean, nx: Float, ny: Float)
        fun onScroll(dx: Int, dy: Int)
    }

    var inputListener: InputListener? = null
    var dragMode = false
        set(on) { field = on; if (!on) letGo() }
    var trackpadMode = false
        set(on) { field = on; invalidate() }
    /** The height the soft keyboard takes: the picture keeps its size, and the place being typed at stays in sight. */
    var keyboard = 0

    private var bitmap: Bitmap? = null
    private var shownBefore: Bitmap? = null
    private val view = Viewport()
    private val place = RectF()
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val hintPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f * resources.displayMetrics.density
    }
    private val hintFill = Paint(Paint.ANTI_ALIAS_FLAG)

    // pointer position in normalised remote coordinates
    private var cursorX = 0.5f
    private var cursorY = 0.5f
    /** The left button is down on the PC because of a finger. */
    private var holding = false

    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop.toFloat()
    private val density = resources.displayMetrics.density
    private val scrollStepPx = 36f * density

    private enum class Mode { NONE, SINGLE, SINGLE_DRAG, TWO_UNDECIDED, ZOOM, SCROLL, PAN, DONE }
    private var mode = Mode.NONE
    private var downX = 0f
    private var downY = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var lastSpan = 0f
    private var startSpan = 0f
    private var focusX = 0f
    private var focusY = 0f
    private var startFocusX = 0f
    private var startFocusY = 0f
    private var twoDownTime = 0L
    private var scrollAccX = 0f
    private var scrollAccY = 0f
    private var longPressFired = false
    private var lastMoveSent = 0L
    private val longPress = Runnable { onLongPress() }

    /** The colour of the ring that marks the pointer in trackpad mode. */
    fun setAccent(color: Int) {
        hintPaint.color = color
        hintFill.color = (color and 0xFFFFFF) or 0x55000000
        invalidate()
    }

    /** Shows [bmp] and returns the picture nothing draws any more, if there is one. */
    fun setFrame(bmp: Bitmap): Bitmap? {
        // the last one may still be on its way to the screen, so it is the one before that
        val done = shownBefore
        shownBefore = bitmap
        bitmap = bmp
        view.picture(bmp.width, bmp.height)
        invalidate()
        return done
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        view.space(w, h, keyboard, cursorX, cursorY)
    }

    fun fitToView() {
        view.fit()
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        val bmp = bitmap ?: return
        // into the place of the PC's screen, however many pixels this picture has
        place.set(view.x, view.y, view.toScreenX(1f), view.toScreenY(1f))
        canvas.drawBitmap(bmp, null, place, paint)
        if (trackpadMode) {
            // show where the pointer is, since the finger is not on it
            val px = view.toScreenX(cursorX)
            val py = view.toScreenY(cursorY)
            val r = 9f * density
            canvas.drawCircle(px, py, r, hintFill)
            canvas.drawCircle(px, py, r, hintPaint)
        }
    }

    // ------------------------------------------------------------- mapping
    /** Where a touch at (px,py) points to, honouring trackpad mode. */
    private fun targetFor(px: Float, py: Float): Pair<Float, Float> {
        if (!trackpadMode) {
            cursorX = view.toPictureX(px)
            cursorY = view.toPictureY(py)
        }
        return cursorX to cursorY
    }

    private fun hold(nx: Float, ny: Float) {
        if (holding) return
        holding = true
        inputListener?.onButton(1, true, nx, ny)
    }

    private fun letGo() {
        if (!holding) return
        holding = false
        inputListener?.onButton(1, false, cursorX, cursorY)
    }

    /** The connection is gone, and the host let go of the buttons itself. */
    fun forgetButtons() {
        holding = false
        mouseButtons = 0
        removeCallbacks(longPress)
        mode = Mode.DONE
    }

    private fun sendMove(nx: Float, ny: Float, force: Boolean = false) {
        val now = SystemClock.uptimeMillis()
        if (!force && now - lastMoveSent < 16) return
        lastMoveSent = now
        inputListener?.onMove(nx, ny)
    }

    // -------------------------------------------------------------- mouse
    // A real mouse (e.g. Bluetooth) is not a finger: the PC pointer follows it while hovering,
    // its buttons are held for real (so dragging selects) and the wheels scroll.
    private var mouseButtons = 0
    private var wheelX = 0f
    private var wheelY = 0f

    private fun isMouse(e: MotionEvent) = e.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE

    private fun onMouse(e: MotionEvent, buttons: Int) {
        cursorX = view.toPictureX(e.x); cursorY = view.toPictureY(e.y)
        val changed = (buttons xor mouseButtons) and MOUSE_MASK
        if (changed == 0) sendMove(cursorX, cursorY)
        for ((bit, button) in MOUSE_BUTTONS) {
            if (changed and bit != 0) inputListener?.onButton(button, buttons and bit != 0, cursorX, cursorY)
        }
        mouseButtons = buttons and MOUSE_MASK
        if (trackpadMode) invalidate()
    }

    override fun onHoverEvent(e: MotionEvent): Boolean {
        if (!isMouse(e) || e.actionMasked == MotionEvent.ACTION_HOVER_EXIT) return super.onHoverEvent(e)
        onMouse(e, e.buttonState)
        return true
    }

    override fun onGenericMotionEvent(e: MotionEvent): Boolean {
        if (!isMouse(e)) return super.onGenericMotionEvent(e)
        when (e.actionMasked) {
            MotionEvent.ACTION_SCROLL -> {
                // high-resolution wheels report fractions of a notch; a reversal starts afresh
                val h = e.getAxisValue(MotionEvent.AXIS_HSCROLL)
                val v = -e.getAxisValue(MotionEvent.AXIS_VSCROLL) // +dy scrolls down on the PC
                wheelX = if (wheelX * h < 0) h else wheelX + h
                wheelY = if (wheelY * v < 0) v else wheelY + v
                val dx = wheelX.toInt()
                val dy = wheelY.toInt()
                if (dx != 0 || dy != 0) {
                    wheelX -= dx; wheelY -= dy
                    inputListener?.onScroll(dx, dy)
                }
            }
            MotionEvent.ACTION_BUTTON_PRESS, MotionEvent.ACTION_BUTTON_RELEASE -> onMouse(e, e.buttonState)
            else -> return super.onGenericMotionEvent(e)
        }
        return true
    }

    // -------------------------------------------------------------- touch
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (isMouse(e)) {
            val buttons = when (e.actionMasked) {
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> 0
                // some pointing devices report no button while pressed: take it as the left one
                else -> e.buttonState.takeIf { it and MOUSE_MASK != 0 } ?: MotionEvent.BUTTON_PRIMARY
            }
            onMouse(e, buttons)
            return true
        }
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                parent?.requestDisallowInterceptTouchEvent(true)
                mode = Mode.SINGLE
                longPressFired = false
                downX = e.x; downY = e.y
                lastX = e.x; lastY = e.y
                postDelayed(longPress, LONG_PRESS_MS)
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                removeCallbacks(longPress)
                letGo()
                when (e.pointerCount) {
                    2 -> {
                        mode = Mode.TWO_UNDECIDED
                        twoDownTime = SystemClock.uptimeMillis()
                        startSpan = span(e); lastSpan = startSpan
                        focusX = focus(e, true); focusY = focus(e, false)
                        startFocusX = focusX; startFocusY = focusY
                        scrollAccX = 0f; scrollAccY = 0f
                    }
                    else -> {
                        mode = Mode.PAN
                        focusX = focus(e, true); focusY = focus(e, false)
                    }
                }
            }
            MotionEvent.ACTION_MOVE -> onMove(e)
            MotionEvent.ACTION_POINTER_UP -> {
                if (mode == Mode.TWO_UNDECIDED &&
                    SystemClock.uptimeMillis() - twoDownTime < TWO_FINGER_TAP_MS) {
                    val (nx, ny) = targetFor(startFocusX, startFocusY)
                    inputListener?.onClick(3, nx, ny)
                }
                if (mode != Mode.PAN || e.pointerCount <= 3) mode = Mode.DONE
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(longPress)
                if (holding) letGo()
                else if (mode == Mode.SINGLE && !longPressFired) {
                    val (nx, ny) = targetFor(e.x, e.y)
                    inputListener?.onClick(1, nx, ny)
                }
                mode = Mode.NONE
            }
            MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(longPress)
                letGo()
                mode = Mode.NONE
            }
        }
        return true
    }

    private fun onMove(e: MotionEvent) {
        when (mode) {
            Mode.SINGLE, Mode.SINGLE_DRAG -> {
                val dx = e.x - lastX
                val dy = e.y - lastY
                if (mode == Mode.SINGLE && hypot(e.x - downX, e.y - downY) > touchSlop) {
                    removeCallbacks(longPress)
                    if (longPressFired && !dragMode) return
                    mode = Mode.SINGLE_DRAG
                    if (dragMode) {
                        val (nx, ny) = targetFor(downX, downY)
                        hold(nx, ny)
                    }
                }
                if (mode == Mode.SINGLE_DRAG) {
                    if (trackpadMode) {
                        cursorX = (cursorX + view.partX(dx) * TRACKPAD_GAIN).coerceIn(0f, 1f)
                        cursorY = (cursorY + view.partY(dy) * TRACKPAD_GAIN).coerceIn(0f, 1f)
                        view.reveal(cursorX, cursorY) // zoomed in, the picture follows the pointer
                        invalidate()
                    } else {
                        cursorX = view.toPictureX(e.x); cursorY = view.toPictureY(e.y)
                    }
                    sendMove(cursorX, cursorY)
                }
                lastX = e.x; lastY = e.y
            }
            Mode.TWO_UNDECIDED, Mode.ZOOM, Mode.SCROLL -> {
                if (e.pointerCount < 2) return
                val s = span(e)
                val fx = focus(e, true)
                val fy = focus(e, false)
                if (mode == Mode.TWO_UNDECIDED) {
                    if (abs(s - startSpan) > touchSlop * 2) mode = Mode.ZOOM
                    else if (hypot(fx - startFocusX, fy - startFocusY) > touchSlop) mode = Mode.SCROLL
                }
                if (mode == Mode.ZOOM) {
                    view.panBy(fx - focusX, fy - focusY)
                    view.zoomBy(if (lastSpan > 0) s / lastSpan else 1f, fx, fy)
                    invalidate()
                } else if (mode == Mode.SCROLL) {
                    scrollAccX += fx - focusX
                    scrollAccY += fy - focusY
                    var stepsX = 0; var stepsY = 0
                    while (scrollAccY <= -scrollStepPx) { stepsY++; scrollAccY += scrollStepPx }
                    while (scrollAccY >= scrollStepPx) { stepsY--; scrollAccY -= scrollStepPx }
                    while (scrollAccX <= -scrollStepPx) { stepsX++; scrollAccX += scrollStepPx }
                    while (scrollAccX >= scrollStepPx) { stepsX--; scrollAccX -= scrollStepPx }
                    if (stepsX != 0 || stepsY != 0) inputListener?.onScroll(stepsX, stepsY)
                }
                lastSpan = s
                focusX = fx; focusY = fy
            }
            Mode.PAN -> {
                if (e.pointerCount < 3) return
                val fx = focus(e, true)
                val fy = focus(e, false)
                view.panBy(fx - focusX, fy - focusY)
                focusX = fx; focusY = fy
                invalidate()
            }
            else -> {}
        }
    }

    private fun onLongPress() {
        if (mode != Mode.SINGLE) return
        longPressFired = true
        val (nx, ny) = targetFor(downX, downY)
        performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS)
        if (dragMode) hold(nx, ny) else inputListener?.onClick(3, nx, ny)
    }

    private fun span(e: MotionEvent): Float =
        hypot(e.getX(1) - e.getX(0), e.getY(1) - e.getY(0))

    private fun focus(e: MotionEvent, x: Boolean): Float {
        var sum = 0f
        val n = e.pointerCount
        for (i in 0 until n) sum += if (x) e.getX(i) else e.getY(i)
        return sum / n
    }

    companion object {
        private const val LONG_PRESS_MS = 450L
        private const val TWO_FINGER_TAP_MS = 250L
        private const val TRACKPAD_GAIN = 1.4f
        private const val MOUSE_MASK =
            MotionEvent.BUTTON_PRIMARY or MotionEvent.BUTTON_SECONDARY or MotionEvent.BUTTON_TERTIARY
        // Android button bit -> host button number (1 left, 2 middle, 3 right)
        private val MOUSE_BUTTONS = listOf(
            MotionEvent.BUTTON_PRIMARY to 1, MotionEvent.BUTTON_TERTIARY to 2, MotionEvent.BUTTON_SECONDARY to 3,
        )
    }
}
