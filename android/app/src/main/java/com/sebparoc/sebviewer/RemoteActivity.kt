package com.sebparoc.sebviewer

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.graphics.Bitmap
import android.net.ConnectivityManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.sebparoc.sebviewer.RemoteSession.Phase
import com.sebparoc.sebviewer.ui.LocalTokens
import com.sebparoc.sebviewer.ui.Over
import com.sebparoc.sebviewer.ui.Panel
import com.sebparoc.sebviewer.ui.PanelActions
import com.sebparoc.sebviewer.ui.PanelButton
import com.sebparoc.sebviewer.ui.PanelSize
import com.sebparoc.sebviewer.ui.RemoteOverlay
import com.sebparoc.sebviewer.ui.SebTheme
import com.sebparoc.sebviewer.ui.StatusPill
import org.json.JSONObject

/**
 * The PC's screen, and the hands on it.
 *
 * The picture and the text field that owns the soft keyboard are plain views; what floats over them is
 * Compose, in views no larger than what they show, so that no touch meant for the PC is lost to them.
 */
class RemoteActivity : ComponentActivity(), RemoteSession.Events, RemoteScreenView.InputListener {
    private lateinit var root: FrameLayout
    private lateinit var screen: RemoteScreenView
    private lateinit var keyInput: KeyboardInputView
    private lateinit var overlay: ComposeView
    private lateinit var prefs: Prefs
    private lateinit var session: RemoteSession
    private val clipboard by lazy { getSystemService(ClipboardManager::class.java) }
    private val clips = ClipSync(System.currentTimeMillis())
    private val modifiers = Modifiers { name, down -> sendKey(name, down) }
    private val hardware = HardwareKeys()
    private val main = Handler(Looper.getMainLooper())

    private var over by mutableStateOf<Over?>(null)
    private var panel by mutableStateOf(false)
    private var panelSize by mutableStateOf(PanelSize.FULL)
    private var keyboard by mutableStateOf(false)
    private var trackpad by mutableStateOf(false)
    private var drag by mutableStateOf(false)
    private var quality by mutableIntStateOf(1)
    private var pill by mutableStateOf(false)
    private var pillPinned = false
    private var note by mutableStateOf<String?>(null)
    private var lastBack = 0L
    private val hidePill = Runnable { pill = false; note = null }
    private val endNote = Runnable { note = null }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        prefs = Prefs(this)
        quality = prefs.quality
        val host = intent.getStringExtra(EXTRA_HOST) ?: ""
        val port = intent.getIntExtra(EXTRA_PORT, 7788)
        val pin = SavedHosts.load(this).find { it.address == host && it.port == port }?.pin.orEmpty().ifEmpty { prefs.oldPin }
        session = RemoteSession(host, port, pin, getSystemService(ConnectivityManager::class.java), this)

        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowInsetsControllerCompat(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        build()
        keepAboveKeyboard()
        if (!prefs.guideShown) over = Over.Guide
        onBackPressedDispatcher.addCallback(this) { back() }
    }

    // -------------------------------------------------------------- views
    private fun build() {
        root = FrameLayout(this)
        screen = RemoteScreenView(this).also { it.inputListener = this }
        keyInput = KeyboardInputView(this).apply {
            onText = ::sendText
            onKey = ::tapKey
            // with the soft keyboard up the IME would eat the mouse's back button to close itself
            onPreImeKey = ::mouseSideButton
        }
        root.addView(screen, FrameLayout.LayoutParams(FILL, FILL))
        root.addView(keyInput, FrameLayout.LayoutParams(1, 1, Gravity.BOTTOM or Gravity.START))
        float(Gravity.TOP or Gravity.CENTER_HORIZONTAL) {
            StatusPill(pill, note, session) {
                pillPinned = !pillPinned
                showPill()
            }
        }
        float(Gravity.BOTTOM or Gravity.END) { PanelButton(!panel && session.phase == Phase.Live) { openPanel(true) } }
        val actions = PanelActions(
            key = ::tapKey, modifiers = modifiers,
            keyboard = { showKeyboard(!keyboard) },
            trackpad = { trackpad = !trackpad; screen.trackpadMode = trackpad },
            drag = { drag = !drag; screen.dragMode = drag },
            paste = ::pasteFromPhone, fit = screen::fitToView,
            more = { over = Over.More }, close = { openPanel(false) },
        )
        float(Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL, FILL) {
            Box(Modifier.fillMaxWidth().onSizeChanged { leaveRoomFor(it.height) }) {
                if (panel) Panel(actions, panelSize, keyboard, trackpad, drag)
            }
        }
        overlay = float(Gravity.CENTER, FILL, FILL) {
            screen.setAccent(LocalTokens.current.accent.fill.toArgb())
            val covered = over != null || session.phase != Phase.Live
            // gone, not only empty: an invisible view on top would swallow every touch
            SideEffect { cover(covered) }
            if (covered) RemoteOverlay(
                session, over, quality,
                onQuality = { quality = it; prefs.quality = it; sendQuality(); over = null },
                onGuide = { over = Over.Guide },
                onDone = { if (over == Over.Guide) prefs.guideShown = true; over = null },
                onLeave = ::finish,
            )
        }
        setContentView(root)
        keyInput.requestFocus()
    }

    private fun float(gravity: Int, width: Int = WRAP, height: Int = WRAP, content: @Composable () -> Unit): ComposeView {
        val v = ComposeView(this)
        v.setContent { SebTheme(prefs.theme, content) }
        root.addView(v, FrameLayout.LayoutParams(width, height, gravity))
        return v
    }

    private var covering = true

    private fun cover(on: Boolean) {
        if (covering == on) return
        covering = on
        overlay.visibility = if (on) View.VISIBLE else View.GONE
        if (!on) keyInput.requestFocus() // a PIN field had it
    }

    /** The picture ends where the panel begins, so nothing of the PC lies hidden under it. */
    private fun leaveRoomFor(height: Int) {
        // the panel's size is known in the middle of a layout, where Android would drop the change
        root.post {
            val lp = screen.layoutParams as FrameLayout.LayoutParams
            if (lp.bottomMargin == height) return@post
            lp.bottomMargin = height
            screen.layoutParams = lp
        }
    }

    private fun keepAboveKeyboard() = ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
        val ime = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
        val cutout = insets.getInsets(WindowInsetsCompat.Type.displayCutout())
        // also covers a keyboard closed with the back gesture
        keyboard = insets.isVisible(WindowInsetsCompat.Type.ime())
        screen.keyboard = ime
        val left = resources.displayMetrics.let { (v.height - ime) / it.density }
        panelSize = if (v.height > 0 && left < ROOM_FOR_ALL_KEYS_DP) PanelSize.ONE_ROW else PanelSize.FULL
        v.setPadding(cutout.left, cutout.top, cutout.right, ime)
        insets
    }

    private fun openPanel(open: Boolean) {
        panel = open
        if (open) showPill()
    }

    private fun showPill() {
        main.removeCallbacks(hidePill)
        pill = true
        if (!pillPinned) main.postDelayed(hidePill, PILL_MS)
    }

    private fun say(text: String) {
        note = text
        main.removeCallbacks(endNote)
        main.postDelayed(endNote, PILL_MS)
        showPill()
    }

    /** Gesture navigation makes an accidental back-swipe easy: leaving takes a second one. */
    private fun back() {
        val now = System.currentTimeMillis()
        when {
            session.phase != Phase.Live -> finish()
            over != null -> { if (over == Over.Guide) prefs.guideShown = true; over = null }
            panel -> openPanel(false)
            now - lastBack < 2000 -> finish()
            else -> { lastBack = now; say(getString(R.string.back_again)) }
        }
    }

    // ------------------------------------------------------------ session
    override fun onStart() {
        super.onStart()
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

    override fun onConnected(name: String, pin: String) {
        SavedHosts.remember(this, SavedHost(name, session.host, session.port, pin))
        sendQuality()
        showPill()
        main.postDelayed(::syncClipboard, 300) // what was copied in another app while this one rested
    }

    override fun onPicture(bitmap: Bitmap): Bitmap? = screen.setFrame(bitmap)

    override fun onDisconnected() {
        modifiers.forget()
        hardware.reset()
        clips.disconnected()
        screen.forgetButtons()
    }

    private fun sendQuality() {
        val cfg = JSONObject().put("t", "cfg")
        when (quality) {
            0 -> cfg.put("w", 1280).put("q", 50).put("fps", 25)
            1 -> cfg.put("w", 1280).put("q", 60).put("fps", 20)
            2 -> cfg.put("w", 1920).put("q", 75).put("fps", 15)
            else -> cfg.put("w", 960).put("q", 40).put("fps", 10)
        }
        session.send(cfg)
    }

    // ----------------------------------------------------------- keyboard
    private fun showKeyboard(show: Boolean) {
        val controller = WindowCompat.getInsetsController(window, keyInput)
        if (!show) return controller.hide(WindowInsetsCompat.Type.ime())
        keyInput.requestFocus()
        // ask once the focus change has been processed, otherwise the request can be ignored
        keyInput.post {
            controller.show(WindowInsetsCompat.Type.ime())
            getSystemService(InputMethodManager::class.java).showSoftInput(keyInput, InputMethodManager.SHOW_IMPLICIT)
        }
    }

    private fun sendKey(name: String, down: Boolean? = null) {
        val key = JSONObject().put("t", "key").put("k", name)
        session.send(if (down == null) key else key.put("d", down))
    }

    private fun tapKey(name: String) {
        sendKey(name)
        modifiers.used()
    }

    private fun sendText(text: String) {
        session.send(JSONObject().put("t", "text").put("s", text))
        modifiers.used()
    }

    /** Ctrl+[key] on the PC. */
    private fun ctrlKey(key: String) {
        modifiers.used()
        sendKey("Control_L", true)
        sendKey(key)
        sendKey("Control_L", false)
    }

    /**
     * Mouse side buttons reach us as BACK / FORWARD keys: back copies on the PC (the
     * clipboard sync then brings it to the phone), forward pastes there.
     */
    private fun mouseSideButton(event: KeyEvent): Boolean {
        val code = event.keyCode
        if (!event.isFromSource(InputDevice.SOURCE_MOUSE) ||
            (code != KeyEvent.KEYCODE_BACK && code != KeyEvent.KEYCODE_FORWARD)) return false
        if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) {
            if (code == KeyEvent.KEYCODE_BACK) ctrlKey("c")
            else {
                sendPhoneClipboard() // unless the PC already has it
                ctrlKey("v")
            }
        }
        return true // the release too, or BACK would still ask about leaving
    }

    /** Hardware keyboards (Bluetooth / USB). */
    @SuppressLint("RestrictedApi") // lint takes Android's own method for androidx's private one
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (mouseSideButton(event)) return true
        val phones = when (event.keyCode) {
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_VOLUME_DOWN,
            KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_APP_SWITCH -> true
            else -> event.deviceId <= 0 // the soft keyboard's
        }
        if (phones || over != null || session.phase != Phase.Live) return super.dispatchKeyEvent(event)
        val out = hardware.translate(
            HardwareKeys.Press(
                event.keyCode, event.action == KeyEvent.ACTION_DOWN, event.repeatCount,
                event.unicodeChar, event.displayLabel, event.metaState,
            ),
        ) ?: return super.dispatchKeyEvent(event)
        for (o in out) when (o) {
            is KeyOut.Text -> sendText(o.text)
            is KeyOut.Key -> if (o.down == null) tapKey(o.name) else sendKey(o.name, o.down)
        }
        return true
    }

    // ---------------------------------------------------------- clipboard
    private fun phoneClipText(): String? =
        clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()?.takeIf { it.isNotEmpty() }

    /** The phone's clipboard to the PC's, if the PC doesn't have it. False when there is nothing to send. */
    private fun sendPhoneClipboard(): Boolean {
        val copiedAt = clipboard.primaryClipDescription?.timestamp ?: 0
        val text = phoneClipText() ?: return false
        if (!ClipSync.fits(text)) {
            say(getString(R.string.clip_too_long))
            return false
        }
        if (clips.offer(text, copiedAt)) session.send(JSONObject().put("t", "clip").put("s", text))
        return true
    }

    /** Paste button: phone clipboard -> PC clipboard, then Ctrl+V on the PC. */
    private fun pasteFromPhone() {
        val text = phoneClipText() ?: return say(getString(R.string.clip_empty))
        if (!sendPhoneClipboard()) return
        ctrlKey("v")
        say(getString(R.string.clip_pasted, preview(text)))
    }

    /** Android only lets the focused app read the clipboard, so what was copied elsewhere goes over on return. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // access is granted a moment after focus, hence the small delay
        if (hasFocus) main.postDelayed(::syncClipboard, 300)
    }

    private fun syncClipboard() {
        if (session.phase != Phase.Live || !hasWindowFocus()) return
        val about = clipboard.primaryClipDescription ?: return
        // looking at the description doesn't make Android announce that the clipboard was read
        if (!clips.isNew(about.timestamp) || !about.hasMimeType("text/*")) return
        val secret = about.extras?.getBoolean(IS_SENSITIVE) == true
        if (secret) return // a password goes only where it is pasted
        if (sendPhoneClipboard()) say(getString(R.string.clip_synced))
    }

    override fun onClipboard(text: String) {
        clipboard.setPrimaryClip(ClipData.newPlainText("SebViewer", text))
        clips.received(text, System.currentTimeMillis())
        say(getString(R.string.clip_copied, preview(text)))
    }

    private fun preview(text: String) = text.trim().take(24).replace('\n', ' ')

    // -------------------------------------------------------------- touch
    override fun onMove(nx: Float, ny: Float) {
        session.send(JSONObject().put("t", "move").put("x", nx.toDouble()).put("y", ny.toDouble()))
    }

    override fun onClick(button: Int, nx: Float, ny: Float) {
        session.send(JSONObject().put("t", "click").put("b", button).put("x", nx.toDouble()).put("y", ny.toDouble()))
        modifiers.used()
        keyInput.resetBuffer() // focus on the PC probably moved; drop stale IME context
    }

    override fun onButton(button: Int, down: Boolean, nx: Float, ny: Float) {
        session.send(
            JSONObject().put("t", "btn").put("b", button).put("d", down).put("x", nx.toDouble()).put("y", ny.toDouble()),
        )
        if (!down) { // a click is over, same as onClick
            modifiers.used()
            keyInput.resetBuffer()
        }
    }

    override fun onScroll(dx: Int, dy: Int) {
        session.send(JSONObject().put("t", "scroll").put("dx", dx).put("dy", dy))
    }

    companion object {
        const val EXTRA_HOST = "host"
        const val EXTRA_PORT = "port"
        private const val FILL = FrameLayout.LayoutParams.MATCH_PARENT
        private const val WRAP = FrameLayout.LayoutParams.WRAP_CONTENT
        private const val PILL_MS = 4000L
        private const val ROOM_FOR_ALL_KEYS_DP = 300
        /** ClipDescription.EXTRA_IS_SENSITIVE, which older Androids' password managers set too. */
        private const val IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"
    }
}
