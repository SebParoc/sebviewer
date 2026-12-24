package com.sebparoc.sviewer.ui

import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.sebparoc.sviewer.R

/** A PC in the list: saved, found on this Wi-Fi, or both. [online] is null while it is being asked. */
data class Pc(
    val name: String, val address: String, val port: Int,
    val discovered: Boolean, val saved: Boolean, val online: Boolean?,
) {
    val key get() = "$address:$port"
}

private sealed interface Above {
    data object Add : Above
    data object Look : Above
    data object Gestures : Above
    data class About(val pc: Pc) : Above
}

@Composable
fun ConnectScreen(
    pcs: List<Pc>, theme: String, onTheme: (String) -> Unit,
    onConnect: (address: String, port: Int) -> Unit, onTerminal: (address: String, port: Int) -> Unit, onForget: (Pc) -> Unit,
) {
    val t = LocalTokens.current
    var over by remember { mutableStateOf<Above?>(null) }
    BackHandler(over != null) { over = null }
    Box(Modifier.fillMaxSize().background(t.window)) {
        // s-style's stage: the one lighter sheet, inset in the darker frame
        val stage = RoundedCornerShape(Radius.xl)
        Column(
            Modifier.safeDrawingPadding().padding(Space.m).fillMaxSize().clip(stage).background(t.stage)
                .border(1.dp, t.line, stage).verticalScroll(rememberScrollState()).padding(bottom = Space.xxl),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Column(Modifier.widthIn(max = 640.dp).padding(horizontal = Space.xl)) {
                Row(Modifier.padding(top = Space.m), verticalAlignment = Alignment.CenterVertically) {
                    Mark(30.dp)
                    Label(stringResource(R.string.app_name), Type.name, t.ink, Modifier.weight(1f).padding(start = Space.m))
                    IconButton(R.drawable.s_palette, stringResource(R.string.look)) { over = Above.Look }
                    IconButton(R.drawable.s_question, stringResource(R.string.gestures_title)) { over = Above.Gestures }
                }
                Label(headline(pcs), Type.headline, t.ink, Modifier.padding(top = Space.xxl, bottom = Space.m))
                Label(stringResource(if (pcs.isEmpty()) R.string.lead_none else R.string.lead_some), Type.reading, t.ink2)
                Column(Modifier.padding(top = Space.xxl), verticalArrangement = Arrangement.spacedBy(Space.m)) {
                    if (pcs.isEmpty()) Command()
                    val next = pcs.firstOrNull { it.online == true }
                    for (pc in pcs) PcRow(
                        pc, pc === next, onLongPress = { over = Above.About(pc) },
                        onTerminal = { onTerminal(pc.address, pc.port) }, onClick = { onConnect(pc.address, pc.port) },
                    )
                    AddRow { over = Above.Add }
                }
            }
        }
        val shown = remember { mutableStateOf<Above>(Above.Add) }
        over?.let { shown.value = it }
        AnimatedVisibility(over != null, enter = fadeIn(Springs.layout()), exit = fadeOut(Springs.layout())) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f))
                    .clickable(remember { MutableInteractionSource() }, indication = null) { over = null },
            )
        }
        AnimatedVisibility(
            over != null, Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(Springs.layout()) { it }, exit = slideOutVertically(Springs.layout()) { it },
        ) {
            Box(Modifier.imePadding().safeDrawingPadding()) {
                when (val o = shown.value) {
                    Above.Add -> AddSheet { address, port -> over = null; onConnect(address, port) }
                    Above.Look -> LookSheet(theme, onTheme)
                    Above.Gestures -> Sheet(stringResource(R.string.gestures_title)) { Gestures(gestureRows()) }
                    is Above.About -> Sheet(o.pc.name) {
                        Label(o.pc.key, Type.small.copy(fontFamily = Mono), t.ink2, Modifier.padding(bottom = Space.m))
                        Button(stringResource(R.string.pc_screen), Modifier.fillMaxWidth(), ButtonKind.PRIMARY) {
                            over = null; onConnect(o.pc.address, o.pc.port)
                        }
                        Button(stringResource(R.string.terminal), Modifier.fillMaxWidth()) {
                            over = null; onTerminal(o.pc.address, o.pc.port)
                        }
                        if (o.pc.saved) Button(stringResource(R.string.forget), Modifier.fillMaxWidth(), ButtonKind.DANGER) {
                            over = null; onForget(o.pc)
                        }
                    }
                }
            }
        }
    }
}

/** What the screen has to say, in one sentence. */
@Composable
private fun headline(pcs: List<Pc>): String {
    val ready = pcs.filter { it.online == true }
    return when {
        pcs.isEmpty() -> stringResource(R.string.head_none)
        ready.size == 1 -> stringResource(R.string.head_ready, ready[0].name)
        ready.size > 1 -> stringResource(R.string.head_ready_many, ready.size)
        pcs.any { it.online == null } -> stringResource(R.string.head_looking)
        pcs.size == 1 -> stringResource(R.string.head_silent, pcs[0].name)
        else -> stringResource(R.string.head_silent_many)
    }
}

@Composable
private fun PcRow(pc: Pc, next: Boolean, onLongPress: () -> Unit, onTerminal: () -> Unit, onClick: () -> Unit) {
    val t = LocalTokens.current
    val shape = RoundedCornerShape(Radius.l)
    Column(
        Modifier.fillMaxWidth().press(onLongClick = onLongPress, onClick = onClick).clip(shape).background(t.raised)
            .border(1.dp, t.line, shape).padding(Space.xl),
        verticalArrangement = Arrangement.spacedBy(Space.xl),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(44.dp).clip(CircleShape).background(t.overlay), contentAlignment = Alignment.Center) {
                Icon(R.drawable.ic_monitor, if (pc.online == true) t.accent.fg else t.ink3, 22.dp)
            }
            Column(Modifier.weight(1f).padding(horizontal = Space.l)) {
                Label(pc.name, Type.heading, t.ink, lines = 1)
                Label(if (pc.port == 7788) pc.address else pc.key, Type.small.copy(fontFamily = Mono), t.ink2, lines = 1)
            }
            val (tone, word) = when (pc.online) {
                true -> t.good.fg to if (pc.discovered) R.string.on_this_wifi else R.string.online
                false -> t.bad.fg to R.string.offline
                null -> t.ink3 to R.string.checking
            }
            Dot(tone)
            Label(stringResource(word), Type.small, t.ink2, Modifier.padding(start = Space.s))
        }
        // the whole card opens the screen; the filled part says so on the one that is ready
        if (next) Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
            Way(R.string.pc_screen, R.drawable.ic_monitor, t.accent.fill, t.accent.on, Modifier.weight(1f))
            Way(R.string.terminal, R.drawable.s_terminal, t.overlay, t.ink, Modifier.weight(1f).press(onClick = onTerminal))
        }
    }
}

/** One of the two ways to a PC. */
@Composable
private fun Way(name: Int, icon: Int, fill: Color, ink: Color, modifier: Modifier) = Row(
    modifier.clip(RoundedCornerShape(Radius.m)).background(fill).padding(Space.l),
    horizontalArrangement = Arrangement.spacedBy(Space.m, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically,
) {
    Icon(icon, ink, 18.dp)
    Label(stringResource(name), Type.heading.copy(fontSize = Type.body.fontSize), ink, lines = 1)
}

@Composable
private fun AddRow(onClick: () -> Unit) {
    val t = LocalTokens.current
    Row(
        Modifier.fillMaxWidth().press(onClick = onClick).padding(horizontal = Space.xl, vertical = Space.xl),
        horizontalArrangement = Arrangement.spacedBy(Space.xl), verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(R.drawable.s_plus, t.accent.fg)
        Label(stringResource(R.string.add_manually), Type.body, t.ink, Modifier.weight(1f))
        Icon(R.drawable.s_chevron_right, t.ink3, 16.dp)
    }
}

/** What to run on the PC, as it is typed there. */
@Composable
private fun Command() {
    val t = LocalTokens.current
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.m)).background(t.sunk).padding(Space.xl),
        horizontalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Label("$", Type.body.copy(fontFamily = Mono), t.ink3)
        Label("s-viewer-host", Type.body.copy(fontFamily = Mono), t.ink)
    }
}

@Composable
private fun AddSheet(onConnect: (String, Int) -> Unit) = Sheet(stringResource(R.string.add_manually)) {
    val t = LocalTokens.current
    var address by rememberSaveable { mutableStateOf("") }
    var port by rememberSaveable { mutableStateOf("7788") }
    val number = port.toIntOrNull()?.takeIf { it in 1..65535 }
    val ready = address.isNotBlank() && number != null
    val go = { if (ready) onConnect(address.trim(), number!!) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Row(horizontalArrangement = Arrangement.spacedBy(Space.l)) {
        Field(
            stringResource(R.string.host_hint), address, { address = it }, Modifier.weight(1f).focusRequester(focus), onDone = go,
            keyboard = KeyboardOptions(KeyboardCapitalization.None, false, KeyboardType.Uri, ImeAction.Go),
        )
        Field(
            stringResource(R.string.port_hint), port, { port = it.filter(Char::isDigit).take(5) }, Modifier.weight(0.4f),
            keyboard = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Go), onDone = go,
        )
    }
    Label(stringResource(R.string.remote_hint), Type.small, t.ink2, Modifier.padding(vertical = Space.m))
    Button(stringResource(R.string.connect), Modifier.fillMaxWidth(), ButtonKind.PRIMARY, ready) { go() }
}

@Composable
private fun LookSheet(theme: String, onTheme: (String) -> Unit) = Sheet(stringResource(R.string.look)) {
    Choices(Themes) { th, place ->
        Choice(th.name, null, th.id == theme, place, lead = {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.xs)) {
                for (c in listOf(th.accent.fill, th.markTo, th.ink2)) Dot(c, 14.dp)
            }
        }) { onTheme(th.id) }
    }
}

@Composable
fun gestureRows(): List<Pair<String, String>> = listOf(
    R.string.g_tap to R.string.g_tap_pc,
    R.string.g_long to R.string.g_long_pc,
    R.string.g_one to R.string.g_one_pc,
    R.string.g_two to R.string.g_two_pc,
    R.string.g_pinch to R.string.g_pinch_pc,
    R.string.g_three to R.string.g_three_pc,
    R.string.g_modifier to R.string.g_modifier_pc,
    R.string.g_mouse to R.string.g_mouse_pc,
).map { (hand, pc) -> stringResource(hand) to stringResource(pc) }
