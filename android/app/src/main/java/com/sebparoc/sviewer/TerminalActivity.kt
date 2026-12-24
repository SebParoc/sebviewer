package com.sebparoc.sviewer

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.addCallback
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.graphics.toArgb
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.sebparoc.sviewer.RemoteSession.Phase
import com.sebparoc.sviewer.ui.DEFAULT_THEME
import com.sebparoc.sviewer.ui.SebTheme
import com.sebparoc.sviewer.ui.TerminalActions
import com.sebparoc.sviewer.ui.TerminalScreen
import com.sebparoc.sviewer.ui.TerminalState
import com.sebparoc.sviewer.ui.TerminalViews
import com.sebparoc.sviewer.ui.Themes
import org.json.JSONArray
import org.json.JSONObject

/**
 * S-term's panes on the phone: a list of them, and one at a time with a line to write in under it. They run on the PC, in
 * S-term's windows there; this shows their text and sends what the user does.
 */
class TerminalActivity : ComponentActivity(), RemoteSession.Events, TerminalView.Listener {
    private lateinit var prefs: Prefs
    private lateinit var session: RemoteSession
    private lateinit var view: TerminalView
    private lateinit var input: TermInput
    private lateinit var direct: KeyboardInputView
    private val state = TerminalState()
    private val modifiers = Modifiers { _, _ -> }
    private val hardware = HardwareKeys()
    private val clipboard by lazy { getSystemService(ClipboardManager::class.java) }
    private val main = Handler(Looper.getMainLooper())
    private val endNote = Runnable { state.note = null }

    /** The columns and rows there is room for, and the pane the PC was asked to show here. */
    private var room: Pair<Int, Int>? = null
    private var asked: String? = null
    /** What was being written in each pane when another one was opened. */
    private val drafts = HashMap<String, String>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val clear = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(clear, clear)
        prefs = Prefs(this)
        session = RemoteSession(PcActivities.which(this), getSystemService(ConnectivityManager::class.java), this, terminal = true)
        state.open = savedInstanceState?.getString("open")
        view = TerminalView(this).also { it.listener = this; it.textSize = prefs.textSize }
        input = TermInput(this).apply {
            onEnter = ::sendLine
            onBackspace = { tapKey("BackSpace") }
            onShortcut = ::shortcut
            onChange = { state.written = it.isNotEmpty() }
        }
        direct = KeyboardInputView(this).apply {
            forCommands()
            onText = { if (!(TermKeys.isOne(it) && shortcut(it))) send(TermKeys.text("type", it)) }
            onKey = ::tapKey
        }
        val actions = TerminalActions(
            open = ::open, close = ::close, new = ::new, answer = ::answer,
            key = ::tapKey, sign = ::sign, send = ::sendLine, paste = ::paste, modifiers = modifiers,
            direct = { state.direct = !state.typesDirectly; showKeyboard() }, keyboard = ::showKeyboard,
            fit = { room?.let { (c, r) -> send(size("size", c, r)) } }, toEnd = view::toEnd,
            screen = { startActivity(PcActivities.screen(this, session.host, session.port)) }, leave = ::finish,
        )
        setContent { SebTheme(prefs.theme) { TerminalScreen(state, session, actions, TerminalViews(view, input, direct)) } }
        onBackPressedDispatcher.addCallback(this) { if (state.open != null && session.phase == Phase.Live) close() else finish() }
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        out.putString("open", state.open)
    }

    override fun onStart() {
        super.onStart()
        val t = (Themes.find { it.id == prefs.theme } ?: Themes.first { it.id == DEFAULT_THEME })
        val palette = IntArray(16) { t.term.palette[it].toArgb() }
        view.look = TerminalView.Look(t.term.ground.toArgb(), t.term.ink.toArgb(), t.term.cursor.toArgb(), palette, t.accent.fill.toArgb())
        session.start()
    }

    override fun onStop() {
        session.stop()
        super.onStop()
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }

    private fun send(m: JSONObject) = session.send(m)

    private fun say(text: String) {
        state.note = text
        main.removeCallbacks(endNote)
        main.postDelayed(endNote, NOTE_MS)
    }

    // -------------------------------------------------------------- the PC
    override fun onConnected(name: String, pin: String) {
        SavedHosts.remember(this, SavedHost(name, session.host, session.port, pin))
        asked = null
        show()
    }

    override fun onDisconnected() {
        modifiers.forget()
        hardware.reset()
        state.opening = false
    }

    override fun onTerminal(said: Said) {
        when (said) {
            is Said.Panes -> {
                state.list = said
                if (state.answered != null && said.panes.none { it.menu == state.answered }) state.answered = null
                input.words = state.pane?.tool != null
            }
            is Said.Screen -> {
                send(TermKeys.message("ack").put("n", said.n))
                if (said.pane != state.open) return
                val other = view.doc.take(said)
                if (state.alt != said.alt) {
                    state.alt = said.alt
                    state.direct = null // another program: as it is usual for that one
                }
                state.held = said.held
                view.changed(other)
            }
            is Said.Back -> if (said.pane == state.open) {
                view.doc.take(said)
                view.changed(false)
            }
            Said.Gone -> {
                if (state.open != null) say(getString(R.string.term_gone))
                asked = null
                leavePane()
            }
            is Said.Opened -> {
                state.opening = false
                open(said.pane)
            }
            is Said.Trouble -> {
                state.opening = false
                state.answered = null
                say(said.msg)
            }
        }
    }

    // ----------------------------------------------------------- the panes
    private fun open(pane: String) {
        if (state.open != pane) {
            leavePane()
            state.open = pane
            input.words = state.pane?.tool != null
            input.put(drafts.remove(pane).orEmpty())
            state.written = input.length() > 0
        }
        show()
    }

    /** Asks for the open pane, once it is known how much of it fits. */
    private fun show() {
        val (pane, size) = (state.open ?: return) to (room ?: return)
        if (session.phase != Phase.Live || asked == pane) return
        asked = pane
        send(size("open", size.first, size.second).put("pane", pane))
    }

    private fun size(what: String, cols: Int, rows: Int) = TermKeys.message(what).put("cols", cols).put("rows", rows)

    private fun close() {
        send(TermKeys.message("close"))
        asked = null
        leavePane()
    }

    /** Back to the list. */
    private fun leavePane() {
        val pane = state.open ?: return
        if (input.length() > 0) drafts[pane] = input.text.toString()
        state.open = null
        state.alt = false
        state.held = true
        state.direct = null
        state.away = false
        modifiers.forget()
        view.show(Doc())
        WindowCompat.getInsetsController(window, view).hide(WindowInsetsCompat.Type.ime())
    }

    private fun new(dir: String?, run: String?) {
        state.opening = true
        send(TermKeys.message("new").put("cwd", dir).put("run", run))
    }

    private fun answer(pane: PaneInfo, pick: Int) {
        val menu = pane.menu ?: return
        state.answered = menu
        val asked = JSONObject().put("options", JSONArray(menu.options)).put("question", JSONArray(menu.question))
        send(TermKeys.message("answer").put("pane", pane.id).put("menu", asked).put("pick", pick))
    }

    // -------------------------------------------------------------- typing
    /** Sends what is written with its Enter; with nothing written, Enter alone. */
    private fun sendLine() {
        if (session.phase != Phase.Live) return // it stays, to be sent when the PC is back
        val text = input.text.toString()
        view.toEnd()
        if (text.isBlank()) return tapKey("Return")
        send(TermKeys.text("say", text))
        input.put("")
    }

    /** A key of the panel, or one that means nothing in the line on the phone. */
    private fun tapKey(name: String) {
        val mods = TermKeys.held(modifiers)
        if (!state.typesDirectly && input.length() > 0 && mods == 0) when (name) {
            // completes what is written: the PC has to have it first
            "Tab" -> {
                send(TermKeys.text("type", input.text.toString()))
                input.put("")
            }
            "Left" -> return input.setSelection((input.selectionStart - 1).coerceAtLeast(0))
            "Right" -> return input.setSelection((input.selectionEnd + 1).coerceAtMost(input.length()))
        }
        send(TermKeys.key(name, mods))
        modifiers.used()
        view.toEnd()
    }

    /** A character with the panel's Ctrl or Alt. */
    private fun shortcut(char: String): Boolean {
        val mods = TermKeys.held(modifiers)
        if (mods and (TermKeys.CTRL or TermKeys.ALT) == 0) return false
        send(TermKeys.key(char, mods))
        modifiers.used()
        return true
    }

    /** A sign that is hard to find on the phone's keyboard; or a key with Ctrl, as "^C". */
    private fun sign(sign: String) = when {
        sign.length == 2 && sign[0] == '^' -> send(TermKeys.key(sign[1].lowercase(), TermKeys.CTRL))
        sign == SHIFT_TAB -> send(TermKeys.key("Tab", TermKeys.SHIFT))
        shortcut(sign) -> {}
        state.typesDirectly -> send(TermKeys.text("type", sign))
        else -> input.insert(sign)
    }

    private fun paste() {
        val clip = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()
        when {
            clip.isNullOrEmpty() -> say(getString(R.string.clip_empty))
            !ClipSync.fits(clip) -> say(getString(R.string.clip_too_long))
            state.typesDirectly -> send(TermKeys.text("paste", clip))
            else -> input.insert(clip)
        }
    }

    private fun showKeyboard() {
        // (after the field that is wanted now is there)
        view.post {
            val field: View = if (state.typesDirectly) direct else input
            field.requestFocus()
            field.post {
                WindowCompat.getInsetsController(window, field).show(WindowInsetsCompat.Type.ime())
                getSystemService(InputMethodManager::class.java).showSoftInput(field, InputMethodManager.SHOW_IMPLICIT)
            }
        }
    }

    /** A Bluetooth or USB keyboard: what is written goes to the line on the phone, what isn't text to the PC. */
    @SuppressLint("RestrictedApi") // lint takes Android's own method for androidx's private one
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val phones = when (event.keyCode) {
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN,
            KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_APP_SWITCH -> true
            else -> event.deviceId <= 0 // the soft keyboard's
        }
        if (phones || state.open == null || session.phase != Phase.Live) return super.dispatchKeyEvent(event)
        val down = event.action == KeyEvent.ACTION_DOWN
        if (event.isCtrlPressed && (event.isShiftPressed || !state.typesDirectly)) when (event.keyCode) {
            KeyEvent.KEYCODE_V -> return true.also { if (down) paste() }
            KeyEvent.KEYCODE_C -> view.selected()?.let { return true.also { _ -> if (down) onCopy(it) } }
        }
        if (!state.typesDirectly && !forPc(event)) {
            if (!input.hasFocus()) input.requestFocus()
            return super.dispatchKeyEvent(event)
        }
        val out = hardware.translate(
            HardwareKeys.Press(event.keyCode, down, event.repeatCount, event.unicodeChar, event.displayLabel, event.metaState),
        ) ?: return super.dispatchKeyEvent(event)
        val mods = (if (event.isShiftPressed) TermKeys.SHIFT else 0) or (if (event.isAltPressed) TermKeys.ALT else 0) or
            (if (event.isCtrlPressed) TermKeys.CTRL else 0)
        for (o in out) when {
            o is KeyOut.Text -> send(TermKeys.text("type", o.text))
            o is KeyOut.Key && o.name !in Keys.MODIFIERS -> when {
                mods != 0 -> send(TermKeys.key(o.name, mods))
                !state.typesDirectly && o.name == "Return" -> sendLine()
                else -> tapKey(o.name)
            }
        }
        return true
    }

    /** Whether a hardware key is the PC's although a line is being written on the phone. */
    private fun forPc(e: KeyEvent): Boolean = when (e.keyCode) {
        KeyEvent.KEYCODE_ESCAPE, KeyEvent.KEYCODE_TAB, KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> true
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT -> input.length() == 0
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> !e.isShiftPressed
        in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> true
        // (The right Alt makes characters on many layouts.)
        else -> e.isCtrlPressed || e.metaState and KeyEvent.META_ALT_LEFT_ON != 0
    }

    // ------------------------------------------------------------ the text
    override fun onRoom(cols: Int, rows: Int) {
        room = cols to rows
        if (asked != null && asked == state.open) send(size("size", cols, rows)) else show()
    }

    override fun onMissing(lines: LongRange) =
        send(TermKeys.message("back").put("epoch", view.doc.epoch).put("from", lines.first).put("to", lines.last + 1))

    override fun onWheel(lines: Int, col: Int, row: Int) =
        send(TermKeys.message("wheel").put("lines", lines).put("col", col).put("row", row))

    override fun onTap(col: Int, row: Int) = send(TermKeys.message("tap").put("col", col).put("row", row))

    override fun onTouched() = showKeyboard()

    override fun onLink(url: String) {
        // what runs on the PC itself is at the PC's address for the phone
        val at = LOCAL.replace(url) { it.groupValues[1] + if (':' in session.host) "[${session.host}]" else session.host }
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(at)))
        } catch (_: ActivityNotFoundException) {
            say(getString(R.string.no_browser))
        }
    }

    override fun onCopy(text: String) {
        clipboard.setPrimaryClip(ClipData.newPlainText("S-viewer", text))
        say(getString(R.string.copied))
    }

    override fun onTextSize(sp: Float) {
        prefs.textSize = sp
    }

    override fun onAway(away: Boolean) {
        state.away = away
    }

    companion object {
        const val SHIFT_TAB = "⇧Tab"
        private const val NOTE_MS = 4000L
        private val LOCAL = Regex("""^(https?://)(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?])(?=[:/]|$)""")
    }
}
