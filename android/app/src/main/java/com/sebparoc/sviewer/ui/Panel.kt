package com.sebparoc.sviewer.ui

import android.view.HapticFeedbackConstants
import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sebparoc.sviewer.Modifiers
import com.sebparoc.sviewer.R
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What the panel does, and what it has to show. */
class PanelActions(
    val key: (String) -> Unit,
    val modifiers: Modifiers,
    val keyboard: () -> Unit,
    val trackpad: () -> Unit,
    val drag: () -> Unit,
    val paste: () -> Unit,
    val fit: () -> Unit,
    val more: () -> Unit,
    val close: () -> Unit,
)

/** How much room the panel may take, from the height the keyboard leaves. */
enum class PanelSize { FULL, ONE_ROW }

/**
 * The keys a phone's keyboard lacks. Upright they are two blocks one above the other; turned, the
 * same two side by side. Everything shows at once: nothing hides past the edge.
 */
@Composable
fun Panel(actions: PanelActions, size: PanelSize, keyboard: Boolean, trackpad: Boolean, drag: Boolean) {
    val t = LocalTokens.current
    BoxWithConstraints(
        Modifier.fillMaxWidth().background(t.window).padding(horizontal = Space.s, vertical = Space.s),
        contentAlignment = Alignment.TopCenter,
    ) {
        val wide = maxWidth >= 600.dp
        var functions by remember { mutableStateOf(false) }
        val gap = Arrangement.spacedBy(5.dp)
        when {
            size == PanelSize.ONE_ROW -> Row(Modifier.fillMaxWidth(), gap) {
                Tool(R.drawable.s_keyboard, R.string.keyboard, keyboard, small = true, onClick = actions.keyboard)
                TypingKeys(actions)
                if (wide) Arrows(actions)
                Tool(R.drawable.s_close, R.string.close_panel, small = true, onClick = actions.close)
            }
            wide -> Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(Space.l)) {
                Column(Modifier.weight(1f).widthIn(max = 560.dp), gap) { Tools(actions, keyboard, trackpad, drag, 48); TypingRow(actions) }
                Column(Modifier.weight(1f).widthIn(max = 560.dp), gap) { MovingRows(actions, functions, 48) { functions = !functions } }
            }
            else -> Column(Modifier.fillMaxWidth(), gap) {
                Tools(actions, keyboard, trackpad, drag, 56)
                TypingRow(actions)
                MovingRows(actions, functions, 44) { functions = !functions }
            }
        }
    }
}

@Composable
private fun Tools(a: PanelActions, keyboard: Boolean, trackpad: Boolean, drag: Boolean, height: Int) =
    Row(Modifier.fillMaxWidth().height(height.dp)) {
        Tool(R.drawable.s_keyboard, R.string.keyboard, keyboard, onClick = a.keyboard)
        Tool(R.drawable.ic_trackpad, R.string.trackpad_mode, trackpad, onClick = a.trackpad)
        Tool(R.drawable.ic_drag, R.string.drag_mode, drag, onClick = a.drag)
        Tool(R.drawable.ic_paste, R.string.paste, onClick = a.paste)
        Tool(R.drawable.ic_fit, R.string.fit_screen, onClick = a.fit)
        Tool(R.drawable.s_sliders, R.string.more, onClick = a.more)
        Tool(R.drawable.s_close, R.string.close_panel, small = true, onClick = a.close)
    }

@Composable
private fun TypingRow(a: PanelActions) = Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(5.dp)) { TypingKeys(a) }

@Composable
private fun RowScope.TypingKeys(a: PanelActions) {
    Key("Esc", a, "Escape")
    Key("Tab", a, "Tab", repeats = true)
    ModifierKey("Ctrl", a.modifiers, "Control_L")
    ModifierKey("Alt", a.modifiers, "Alt_L")
    ModifierKey("Shift", a.modifiers, "Shift_L")
    ModifierKey("Win", a.modifiers, "Super_L")
    Key(stringResource(R.string.key_backspace), a, "BackSpace", R.drawable.ic_backspace, repeats = true)
}

@Composable
private fun RowScope.Arrows(a: PanelActions) {
    Key(stringResource(R.string.key_left), a, "Left", R.drawable.s_arrow_left, repeats = true)
    Key(stringResource(R.string.key_down), a, "Down", R.drawable.s_arrow_down, repeats = true)
    Key(stringResource(R.string.key_up), a, "Up", R.drawable.s_arrow_up, repeats = true)
    Key(stringResource(R.string.key_right), a, "Right", R.drawable.s_arrow_right, repeats = true)
}

/** Moving about, with the arrows where a keyboard has them; or F1 to F12 in their place. */
@Composable
private fun MovingRows(a: PanelActions, functions: Boolean, height: Int, onFunctions: () -> Unit) {
    @Composable
    fun row(keys: @Composable RowScope.() -> Unit) = Row(Modifier.fillMaxWidth().height(height.dp), Arrangement.spacedBy(5.dp)) { keys() }
    if (functions) {
        row { for (n in 1..6) Key("F$n", a, "F$n"); Key("Print", a, "Print") }
        row { Toggle("Fn", true, onFunctions); for (n in 7..12) Key("F$n", a, "F$n") }
        return
    }
    row {
        Key("Home", a, "Home")
        Key("End", a, "End")
        Key("PgUp", a, "Page_Up", repeats = true)
        Key(stringResource(R.string.key_up), a, "Up", R.drawable.s_arrow_up, repeats = true)
        Key("PgDn", a, "Page_Down", repeats = true)
        Key("Del", a, "Delete", repeats = true)
        Key("Enter", a, "Return")
    }
    row {
        Toggle("Fn", false, onFunctions)
        Key(stringResource(R.string.key_play), a, "XF86AudioPlay", R.drawable.s_play)
        Key(stringResource(R.string.key_left), a, "Left", R.drawable.s_arrow_left, repeats = true)
        Key(stringResource(R.string.key_down), a, "Down", R.drawable.s_arrow_down, repeats = true)
        Key(stringResource(R.string.key_right), a, "Right", R.drawable.s_arrow_right, repeats = true)
        Key("Vol−", a, "XF86AudioLowerVolume", repeats = true)
        Key("Vol+", a, "XF86AudioRaiseVolume", repeats = true)
    }
}

/** What a key looks like: its ground, its edge and its ink. */
@Composable
private fun RowScope.Cap(
    label: String, @DrawableRes icon: Int?, fill: Color, ink: Color, edge: Color, modifier: Modifier,
) {
    val t = LocalTokens.current
    val shape = RoundedCornerShape(Radius.m)
    val ground by animateColorAsState(fill, Springs.feedback(), label = "key")
    Box(
        Modifier.weight(1f).height(44.dp).then(modifier).clip(shape).background(ground)
            .border(1.dp, if (edge == Color.Unspecified) t.line else edge, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (icon != null) Icon(icon, ink, 18.dp)
        else Label(label, Type.caption, ink, lines = 1)
    }
}

@Composable
private fun RowScope.Key(label: String, a: PanelActions, name: String, @DrawableRes icon: Int? = null, repeats: Boolean = false) =
    Key(label, icon, repeats) { a.key(name) }

/** A key that acts when it is touched, and again and again while it is held if it [repeats]. */
@Composable
internal fun RowScope.Key(label: String, @DrawableRes icon: Int? = null, repeats: Boolean = false, onPress: () -> Unit) {
    val t = LocalTokens.current
    var down by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val view = LocalView.current
    val act by rememberUpdatedState(onPress)
    Cap(
        label, icon, if (down) t.pressed else t.raised, t.ink, Color.Unspecified,
        Modifier.semantics { contentDescription = label; role = Role.Button; onClick { act(); true } }
            .pointerInput(repeats) {
                awaitEachGesture {
                    awaitFirstDown().consume()
                    down = true
                    view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    act()
                    val again = if (repeats) scope.launch {
                        delay(REPEAT_AFTER_MS)
                        while (true) { act(); delay(REPEAT_EVERY_MS) }
                    } else null
                    try { waitForUpOrCancellation()?.consume() } finally { again?.cancel(); down = false }
                }
            },
    )
}

/** Ctrl and its like: a tap holds it for one key, holding it locks it. */
@Composable
internal fun RowScope.ModifierKey(label: String, modifiers: Modifiers, name: String) {
    val t = LocalTokens.current
    val hold = modifiers[name]
    val locked = hold == Modifiers.Hold.LOCKED
    Cap(
        label, null,
        if (locked) t.accent.fill else if (hold != null) t.selected else t.raised,
        if (locked) t.accent.on else if (hold != null) t.accent.fg else t.ink,
        if (hold != null) t.accent.fill else Color.Unspecified,
        Modifier.semantics { selected = hold != null }
            .press(label, onLongClick = { modifiers.lock(name) }) { modifiers.toggle(name) },
    )
}

@Composable
private fun RowScope.Toggle(label: String, on: Boolean, onClick: () -> Unit) {
    val t = LocalTokens.current
    Cap(
        label, null, if (on) t.selected else t.raised, if (on) t.accent.fg else t.ink,
        if (on) t.accent.fill else Color.Unspecified, Modifier.semantics { selected = on }.press(label, onClick = onClick),
    )
}

@Composable
private fun RowScope.Tool(@DrawableRes icon: Int, label: Int, on: Boolean = false, small: Boolean = false, onClick: () -> Unit) {
    val t = LocalTokens.current
    val name = stringResource(label)
    val fill by animateColorAsState(if (on) t.selected else Color.Transparent, Springs.select(), label = "tool")
    val ink = if (on) t.accent.fg else t.ink2
    Column(
        Modifier.weight(if (small) 0.7f else 1f).then(if (small) Modifier.height(44.dp) else Modifier.fillMaxHeight())
            .semantics { selected = on }.press(name, onClick = onClick).clip(RoundedCornerShape(Radius.m)).background(fill),
        verticalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(icon, ink, 20.dp)
        if (!small) Label(name, Type.caption.copy(fontSize = TOOL_LABEL), ink, lines = 1)
    }
}

private val TOOL_LABEL = 11.sp
private const val REPEAT_AFTER_MS = 400L
private const val REPEAT_EVERY_MS = 45L
