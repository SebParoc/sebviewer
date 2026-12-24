package com.sebparoc.sviewer.ui

import android.annotation.SuppressLint
import android.os.Build
import android.view.View
import android.view.ViewGroup
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.res.ResourcesCompat
import com.sebparoc.sviewer.Folder
import com.sebparoc.sviewer.KeyboardInputView
import com.sebparoc.sviewer.Menu
import com.sebparoc.sviewer.Modifiers
import com.sebparoc.sviewer.PaneInfo
import com.sebparoc.sviewer.R
import com.sebparoc.sviewer.RemoteSession
import com.sebparoc.sviewer.RemoteSession.Phase
import com.sebparoc.sviewer.Said
import com.sebparoc.sviewer.TermInput
import com.sebparoc.sviewer.TerminalActivity
import com.sebparoc.sviewer.TerminalView
import kotlinx.coroutines.delay

/** What the terminal section shows. */
class TerminalState {
    /** Null until the PC has said which there are. */
    var list by mutableStateOf<Said.Panes?>(null)
    var open by mutableStateOf<String?>(null)
    /** A full-screen program is in the open pane; and the pane has the phone's size. */
    var alt by mutableStateOf(false)
    var held by mutableStateOf(true)
    /** The user scrolled up. */
    var away by mutableStateOf(false)
    /** Whether something is written in the line on the phone. */
    var written by mutableStateOf(false)
    /** What the user chose about typing; null leaves it to the program. */
    var direct by mutableStateOf<Boolean?>(null)
    /** A question that was just answered here. */
    var answered by mutableStateOf<Menu?>(null)
    var opening by mutableStateOf(false)
    var note by mutableStateOf<String?>(null)

    val pane get() = list?.panes?.find { it.id == open }
    /** Each key goes to the PC at once: a full-screen program has no line to write in, but an agent has. */
    val typesDirectly get() = direct ?: (alt && pane?.tool == null)
}

class TerminalActions(
    val open: (String) -> Unit, val close: () -> Unit,
    val new: (dir: String?, run: String?) -> Unit, val answer: (PaneInfo, Int) -> Unit,
    val key: (String) -> Unit, val sign: (String) -> Unit, val send: () -> Unit, val paste: () -> Unit, val modifiers: Modifiers,
    val direct: () -> Unit, val keyboard: () -> Unit, val fit: () -> Unit, val toEnd: () -> Unit,
    val screen: () -> Unit, val leave: () -> Unit,
)

/** The parts that are plain views: the text, the line to write in, and what takes each key at once. */
class TerminalViews(val text: TerminalView, val line: TermInput, val direct: KeyboardInputView)

@Composable
fun TerminalScreen(state: TerminalState, session: RemoteSession, actions: TerminalActions, views: TerminalViews) {
    val t = LocalTokens.current
    var sheet by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(t.window)) {
        if (state.open == null) PaneList(state, session, actions) { sheet = true } else Pane(state, actions, views)
        Note(state.note, Modifier.align(Alignment.TopCenter))

        if (state.open == null) BackHandler(sheet) { sheet = false }
        AnimatedVisibility(sheet, enter = fadeIn(Springs.layout()), exit = fadeOut(Springs.layout())) {
            Shade { sheet = false }
        }
        AnimatedVisibility(
            sheet, Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(Springs.layout()) { it }, exit = slideOutVertically(Springs.layout()) { it },
        ) { Box(Modifier.safeDrawingPadding()) { NewSheet(state) { dir, run -> sheet = false; actions.new(dir, run) } } }

        val phase = session.phase
        if (phase != Phase.Live) {
            // coming back from another app takes a moment: nothing flashes for that
            val waits = phase is Phase.Connecting || phase is Phase.Reconnecting
            var shown by remember(waits) { mutableStateOf(!waits) }
            LaunchedEffect(waits) { if (waits) delay(500); shown = true }
            Box(Modifier.fillMaxSize().clickable(remember { MutableInteractionSource() }, indication = null) {}) {
                if (shown) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f)).imePadding(), contentAlignment = Alignment.Center) {
                    NotLive(session, actions.leave)
                }
            }
        }
    }
}

@Composable
private fun Shade(onClick: () -> Unit) = Box(
    Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f))
        .clickable(remember { MutableInteractionSource() }, indication = null, onClick = onClick),
)

/** One line about what just happened. */
@Composable
private fun Note(note: String?, modifier: Modifier) {
    val t = LocalTokens.current
    val last = remember { mutableStateOf("") }
    note?.let { last.value = it }
    AnimatedVisibility(note != null, modifier, enter = fadeIn(Springs.layout()), exit = fadeOut(Springs.layout())) {
        Box(
            Modifier.safeDrawingPadding().padding(horizontal = Space.xl).padding(top = 56.dp).clip(RoundedCornerShape(Radius.l))
                .background(t.overlay).border(1.dp, t.line, RoundedCornerShape(Radius.l)).padding(horizontal = Space.xl, vertical = Space.m),
        ) { Label(last.value, Type.small, t.ink) }
    }
}

// ---------------------------------------------------------------------------------------------- the list

@Composable
private fun PaneList(state: TerminalState, session: RemoteSession, actions: TerminalActions, onNew: () -> Unit) {
    val t = LocalTokens.current
    val stage = RoundedCornerShape(Radius.xl)
    val list = state.list
    // "5 min" becomes "6 min" while one looks
    var now by remember { mutableLongStateOf(System.currentTimeMillis() / 1000) }
    LaunchedEffect(list) { while (true) { now = System.currentTimeMillis() / 1000; delay(20_000) } }
    Column(
        Modifier.safeDrawingPadding().padding(Space.m).fillMaxSize().clip(stage).background(t.stage)
            .border(1.dp, t.line, stage).verticalScroll(rememberScrollState()).padding(bottom = Space.xxl),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.widthIn(max = 640.dp).padding(horizontal = Space.xl)) {
            Row(Modifier.padding(top = Space.m), verticalAlignment = Alignment.CenterVertically) {
                Mark(30.dp)
                Label(session.name, Type.name, t.ink, Modifier.weight(1f).padding(start = Space.m), lines = 1)
                IconButton(R.drawable.ic_monitor, stringResource(R.string.open_screen), onClick = actions.screen)
            }
            Label(headline(list), Type.headline, t.ink, Modifier.padding(top = Space.xxl, bottom = Space.m))
            why(list?.state)?.let { Label(stringResource(it), Type.reading, t.ink2) }
            Column(Modifier.padding(top = Space.xl), verticalArrangement = Arrangement.spacedBy(Space.m)) {
                for ((_, panes) in list?.panes.orEmpty().groupBy { it.root }) {
                    Row(Modifier.padding(top = Space.m), Arrangement.spacedBy(Space.m), Alignment.CenterVertically) {
                        Label(panes[0].place.ifEmpty { stringResource(R.string.elsewhere) }, Type.heading, t.ink, lines = 1)
                        panes[0].branch?.let { Label(it, Type.small.copy(fontFamily = Mono), t.ink3, lines = 1) }
                    }
                    for (p in panes) PaneRow(p, now, state.answered != null && p.menu == state.answered, actions)
                }
                if (list != null && list.state in listOf("ok", "closed")) Button(
                    stringResource(if (state.opening) R.string.term_opening else R.string.term_new),
                    Modifier.fillMaxWidth().padding(top = Space.m), if (list.panes.isEmpty()) ButtonKind.PRIMARY else ButtonKind.PLAIN,
                    enabled = !state.opening, onClick = onNew,
                )
            }
        }
    }
}

/** What is going on over there, in one sentence. */
@Composable
private fun headline(list: Said.Panes?): String {
    val asks = list?.panes.orEmpty().filter { it.state == "blocked" }
    val works = list?.panes.orEmpty().count { it.state == "working" }
    return when {
        list == null -> stringResource(R.string.term_looking)
        list.state != "ok" -> stringResource(R.string.term_none)
        asks.size == 1 -> stringResource(R.string.term_asks, asks[0].name)
        asks.size > 1 -> stringResource(R.string.term_ask, asks.size)
        works > 0 -> pluralStringResource(R.plurals.term_work, works, works)
        list.panes.isEmpty() -> stringResource(R.string.term_none)
        else -> pluralStringResource(R.plurals.term_open, list.panes.size, list.panes.size)
    }
}

private fun why(state: String?): Int? = when (state) {
    "closed" -> R.string.term_closed
    "missing" -> R.string.term_missing
    "old" -> R.string.term_old
    "off" -> R.string.term_off
    else -> null
}

private fun hue(p: PaneInfo): Color? = p.hue?.let { runCatching { Color(android.graphics.Color.parseColor(it)) }.getOrNull() }

/** What a pane is at, in a word and its colour. */
@Composable
private fun doing(p: PaneInfo): Pair<String, Color> {
    val t = LocalTokens.current
    return when {
        p.tool != null -> when (p.state) {
            "blocked" -> stringResource(R.string.agent_asks) to t.warning.fg
            "working" -> stringResource(R.string.agent_works) to t.accent.fg
            "done" -> stringResource(R.string.agent_done) to t.good.fg
            "error" -> stringResource(R.string.agent_error) to t.bad.fg
            else -> stringResource(R.string.agent_ready) to t.ink2
        }
        p.runs -> stringResource(R.string.shell_runs) to t.accent.fg
        p.ran == null -> stringResource(R.string.shell_ready) to t.ink2
        p.code != null && p.code != 0 -> stringResource(R.string.shell_failed, p.code) to t.bad.fg
        else -> stringResource(R.string.shell_ended) to t.ink2
    }
}

@Composable
private fun PaneRow(p: PaneInfo, now: Long, answered: Boolean, actions: TerminalActions) {
    val t = LocalTokens.current
    val shape = RoundedCornerShape(Radius.l)
    val (word, tone) = doing(p)
    Column(
        Modifier.fillMaxWidth().press { actions.open(p.id) }.clip(shape).background(t.raised).border(1.dp, t.line, shape).padding(Space.l),
        verticalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Space.l), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(36.dp).clip(CircleShape).background(t.overlay), contentAlignment = Alignment.Center) {
                Icon(if (p.tool != null) R.drawable.s_sparkle else R.drawable.s_terminal, hue(p) ?: t.ink2, 18.dp)
            }
            Column(Modifier.weight(1f)) {
                Label(p.name, Type.body, t.ink, lines = 1)
                Row(horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.CenterVertically) {
                    Label(word, Type.small, tone, lines = 1)
                    // (a question is written out below)
                    val what = if (p.tool != null) p.msg.takeIf { p.state != "blocked" } else p.ran
                    if (what != null) Label(what, if (p.tool != null) Type.small else Type.small.copy(fontFamily = Mono, fontSize = Type.caption.fontSize), t.ink2, lines = 1)
                }
            }
            if (p.unseen) Dot(t.accent.fill)
            p.since?.let { Label(ago(now - it), Type.caption, t.ink3) }
        }
        if (p.state == "blocked") Question(p, answered, actions)
    }
}

/** What an agent asks, and its answers as buttons. */
@Composable
private fun Question(p: PaneInfo, answered: Boolean, actions: TerminalActions) {
    val t = LocalTokens.current
    p.msg?.let { Label(it, Type.small, t.ink, lines = 6) }
    p.menu?.labels?.forEachIndexed { i, label ->
        Box(
            Modifier.fillMaxWidth().press(enabled = !answered) { actions.answer(p, i) }.clip(RoundedCornerShape(Radius.m)).background(t.overlay)
                .padding(horizontal = Space.l, vertical = 10.dp),
        ) { Label(label, Type.body, if (answered) t.inkOff else t.ink, lines = 2) }
    }
}

@Composable
private fun ago(seconds: Long): String = when {
    seconds < 60 -> stringResource(R.string.ago_now)
    seconds < 3600 -> stringResource(R.string.ago_min, seconds / 60)
    seconds < 86400 -> stringResource(R.string.ago_h, seconds / 3600)
    else -> stringResource(R.string.ago_d, seconds / 86400)
}

/** Where a new terminal opens and what begins in it. */
@Composable
private fun NewSheet(state: TerminalState, onNew: (dir: String?, run: String?) -> Unit) = Sheet(stringResource(R.string.term_new)) {
    val t = LocalTokens.current
    // the projects with something open first, then S-term's latest folders
    val folders = remember(state.list) {
        val open = state.list?.panes.orEmpty().filter { it.root.isNotEmpty() }.map { Folder(it.root, it.place, it.branch) }
        (open + state.list?.folders.orEmpty()).distinctBy { it.dir }.take(8)
    }
    var dir by remember { mutableStateOf(folders.firstOrNull()?.dir) }
    Choices(folders) { f, place ->
        Choice(f.name, f.dir, f.dir == dir, place, lead = { Icon(R.drawable.s_folder, t.ink2) }) { dir = f.dir }
    }
    Row(Modifier.padding(top = Space.m), Arrangement.spacedBy(Space.m)) {
        Button(stringResource(R.string.shell), Modifier.weight(1f), ButtonKind.PRIMARY) { onNew(dir, null) }
        Button("Claude", Modifier.weight(1f)) { onNew(dir, "claude") }
        Button("Codex", Modifier.weight(1f)) { onNew(dir, "codex") }
    }
}

// ---------------------------------------------------------------------------------------------- a pane

private val TOP = 52.dp
private val KEY_ROW = 49.dp
private val BAR = 56.dp

@Composable
private fun Pane(state: TerminalState, actions: TerminalActions, views: TerminalViews) {
    val t = LocalTokens.current
    BoxWithConstraints(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars.union(WindowInsets.displayCutout))) {
        val rows = if (maxHeight < 480.dp) 1 else 2
        // the pane keeps its rows when the keyboard opens, a question comes, or what is written takes more lines
        val full = with(LocalDensity.current) { (maxHeight - TOP - KEY_ROW * rows - Space.s - BAR).roundToPx() }
        SideEffect { views.text.fullHeight = full }
        Column(Modifier.fillMaxSize().imePadding()) {
            PaneBar(state, actions)
            Box(Modifier.weight(1f).fillMaxWidth().background(t.term.ground)) {
                Plain(views.text, Modifier.fillMaxSize().clipToBounds())
                if (!state.held) Taken(Modifier.align(Alignment.TopCenter), actions.fit)
                if (state.away) Box(
                    Modifier.align(Alignment.BottomEnd).padding(Space.l).press(stringResource(R.string.to_end), onClick = actions.toEnd).size(44.dp)
                        .clip(CircleShape).background(t.overlay).border(1.dp, t.line, CircleShape),
                    contentAlignment = Alignment.Center,
                ) { Icon(R.drawable.s_arrow_down, t.accent.fg) }
            }
            val asks = state.pane?.takeIf { it.menu != null }
            if (asks != null) Column(
                Modifier.fillMaxWidth().background(t.stage).heightIn(max = 220.dp).verticalScroll(rememberScrollState()).padding(Space.m),
                verticalArrangement = Arrangement.spacedBy(Space.s),
            ) { Question(asks.copy(msg = null), asks.menu == state.answered, actions) }
            Keys(state, actions, rows)
            WriteBar(state, actions, views)
        }
    }
}

@Composable
private fun PaneBar(state: TerminalState, actions: TerminalActions) {
    val t = LocalTokens.current
    val p = state.pane
    Row(Modifier.fillMaxWidth().height(TOP).padding(horizontal = Space.xs), verticalAlignment = Alignment.CenterVertically) {
        IconButton(R.drawable.s_arrow_left, stringResource(R.string.all_terminals), onClick = actions.close)
        if (p?.tool != null) Icon(R.drawable.s_sparkle, hue(p) ?: t.ink2, 18.dp, Modifier.padding(end = Space.xs))
        Column(Modifier.weight(1f).padding(horizontal = Space.xs)) {
            Label(p?.name ?: stringResource(R.string.shell), Type.body, t.ink, lines = 1)
            if (p != null) Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                val (word, tone) = doing(p)
                Label(word, Type.caption, tone, lines = 1)
                Label(listOfNotNull(p.place.ifEmpty { null }, p.branch).joinToString(" · "), Type.caption, t.ink3, lines = 1)
            }
        }
        // (something else needs the user)
        val others = state.list?.panes.orEmpty().count { it.id != state.open && it.state == "blocked" }
        if (others > 0) Box(
            Modifier.press(stringResource(R.string.others_ask, others), onClick = actions.close).clip(CircleShape).background(t.warning.soft)
                .padding(horizontal = Space.m, vertical = Space.xs),
        ) { Label(stringResource(R.string.others_ask, others), Type.caption, t.warning.fg, lines = 1) }
        IconButton(R.drawable.ic_monitor, stringResource(R.string.open_screen), onClick = actions.screen)
    }
}

/** The pane was used at the PC and has its size there. */
@Composable
private fun Taken(modifier: Modifier, onFit: () -> Unit) {
    val t = LocalTokens.current
    Row(
        modifier.padding(Space.m).press(onClick = onFit).clip(CircleShape).background(t.overlay).border(1.dp, t.line, CircleShape)
            .padding(horizontal = Space.xl, vertical = Space.m),
        horizontalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Label(stringResource(R.string.term_taken), Type.small, t.ink2)
        Label(stringResource(R.string.term_fit), Type.small, t.accent.fg)
    }
}

/** The keys a phone's keyboard lacks, and in a second row what this program is often told. */
@Composable
private fun Keys(state: TerminalState, a: TerminalActions, rows: Int) {
    val t = LocalTokens.current
    @Composable
    fun row(keys: @Composable RowScope.() -> Unit) = Row(Modifier.fillMaxWidth().height(KEY_ROW - 5.dp), Arrangement.spacedBy(5.dp)) { keys() }
    Column(
        Modifier.fillMaxWidth().background(t.window).padding(horizontal = Space.s).padding(top = Space.s),
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        if (rows > 1) row {
            when {
                state.typesDirectly -> for (k in listOf("Home", "End", "PgUp", "PgDn")) Key(k, repeats = true) { a.key(NAMES[k] ?: k) }
                state.pane?.tool != null -> for (k in listOf(TerminalActivity.SHIFT_TAB, "^O", "@")) Key(k) { a.sign(k) }
                else -> for (k in listOf("^D", "^R", "~", "-")) Key(k) { a.sign(k) }
            }
            for (k in listOf("^C", "/", "|")) Key(k) { a.sign(k) }
            Key(stringResource(R.string.paste), R.drawable.ic_paste) { a.paste() }
        }
        row {
            Key("Esc") { a.key("Escape") }
            Key("Tab", repeats = true) { a.key("Tab") }
            ModifierKey("Ctrl", a.modifiers, "Control_L")
            ModifierKey("Alt", a.modifiers, "Alt_L")
            Key(stringResource(R.string.key_left), R.drawable.s_arrow_left, repeats = true) { a.key("Left") }
            Key(stringResource(R.string.key_down), R.drawable.s_arrow_down, repeats = true) { a.key("Down") }
            Key(stringResource(R.string.key_up), R.drawable.s_arrow_up, repeats = true) { a.key("Up") }
            Key(stringResource(R.string.key_right), R.drawable.s_arrow_right, repeats = true) { a.key("Right") }
        }
    }
}

private val NAMES = mapOf("PgUp" to "Page_Up", "PgDn" to "Page_Down")

/** Where one writes: a line that goes to the PC when it is ready, or, with the button at its left, each key at once. */
@Composable
private fun WriteBar(state: TerminalState, a: TerminalActions, views: TerminalViews) {
    val t = LocalTokens.current
    val direct = state.typesDirectly
    val agent = state.pane?.tool != null
    // the open keyboard goes over to the other field when a full-screen program begins or ends
    val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    LaunchedEffect(direct) { if (typing) a.keyboard() }
    Row(
        Modifier.fillMaxWidth().background(t.window).padding(horizontal = Space.s, vertical = Space.s),
        horizontalArrangement = Arrangement.spacedBy(Space.s), verticalAlignment = Alignment.Bottom,
    ) {
        Box(
            Modifier.semantics { selected = direct }.press(stringResource(R.string.type_directly), onClick = a.direct).size(44.dp)
                .clip(RoundedCornerShape(Radius.m)).background(if (direct) t.selected else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) { Icon(R.drawable.s_keyboard, if (direct) t.accent.fg else t.ink2) }
        Box(
            Modifier.weight(1f).heightIn(min = 44.dp).clip(RoundedCornerShape(Radius.m)).background(t.sunk)
                .border(1.dp, t.lineStrong, RoundedCornerShape(Radius.m)),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (direct) {
                Box(Modifier.fillMaxWidth().press(onClick = a.keyboard).padding(horizontal = Space.l, vertical = Space.m)) {
                    Label(stringResource(R.string.typing_directly), Type.small, t.ink2, lines = 1)
                }
                Plain(views.direct, Modifier.size(1.dp))
            } else {
                val hint = stringResource(if (agent) R.string.write_agent else R.string.write_shell)
                Plain(views.line, Modifier.fillMaxWidth()) {
                    val d = resources.displayMetrics.density
                    setPadding((12 * d).toInt(), (11 * d).toInt(), (12 * d).toInt(), (11 * d).toInt())
                    setTextColor(t.ink.toArgb())
                    setHintTextColor(t.ink3.toArgb())
                    highlightColor = t.accent.soft.toArgb()
                    if (Build.VERSION.SDK_INT >= 29) for (d in listOf(textCursorDrawable, textSelectHandle, textSelectHandleLeft, textSelectHandleRight)) d?.setTint(t.accent.fill.toArgb())
                    this.hint = hint
                    textSize = if (agent) 15.5f else 14f
                    typeface = ResourcesCompat.getFont(context, if (agent) R.font.inter_regular else R.font.jetbrains_mono)
                }
            }
        }
        if (!direct) Box(
            Modifier.press(stringResource(if (state.written) R.string.send else R.string.key_enter), onClick = a.send).size(44.dp)
                .clip(CircleShape).background(if (state.written) t.accent.fill else t.overlay),
            contentAlignment = Alignment.Center,
        ) {
            if (state.written) Icon(R.drawable.s_arrow_up, t.accent.on) else Label("⏎", Type.heading.copy(fontFamily = Mono), t.ink)
        }
    }
}

/** One of the activity's own views, which stays the same one while it comes and goes here. */
@SuppressLint("ViewConstructor")
@Composable
private fun <V : View> Plain(view: V, modifier: Modifier, update: V.() -> Unit = {}) = AndroidView(
    factory = { (view.parent as? ViewGroup)?.removeView(view); view }, modifier = modifier, update = update,
)
