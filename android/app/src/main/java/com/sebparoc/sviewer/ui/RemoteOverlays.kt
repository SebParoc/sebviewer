package com.sebparoc.sviewer.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.sebparoc.sviewer.R
import com.sebparoc.sviewer.RemoteSession
import com.sebparoc.sviewer.RemoteSession.Phase
import com.sebparoc.sviewer.Trouble
import kotlinx.coroutines.delay

/** What lies over the PC's picture. */
sealed interface Over {
    data object Guide : Over
    data object More : Over
}

/** One line about the connection, or about what just happened, at the top of the picture. */
@Composable
fun StatusPill(shown: Boolean, note: String?, session: RemoteSession, onClick: () -> Unit) {
    val t = LocalTokens.current
    val s = session.stats
    val live = session.phase == Phase.Live
    AnimatedVisibility(shown, enter = fadeIn(Springs.layout()), exit = fadeOut(Springs.layout())) {
        Row(
            Modifier.padding(Space.m).press(stringResource(R.string.cd_status), onClick = onClick).clip(CircleShape)
                .background(t.overlay).border(1.dp, t.line, CircleShape).padding(horizontal = Space.xl, vertical = Space.m),
            horizontalArrangement = Arrangement.spacedBy(Space.m), verticalAlignment = Alignment.CenterVertically,
        ) {
            Dot(if (!live || s.latencyMs >= 250) t.bad.fg else if (s.latencyMs >= 80) t.warning.fg else t.good.fg)
            if (note != null) Label(note, Type.small, t.ink, lines = 1)
            else {
                Label(session.name, Type.small, t.ink, lines = 1)
                val rate = if (s.kbps >= 1024) "%.1f MB/s".format(s.kbps / 1024.0) else "${s.kbps} KB/s"
                val delay = if (s.latencyMs >= 0) "${s.latencyMs} ms · " else ""
                Label("$delay${s.fps} fps · $rate", Type.caption.copy(fontFamily = Mono), t.ink2, lines = 1)
            }
        }
    }
}

/** Opens the panel; it is out of the way while the panel is there. */
@Composable
fun PanelButton(shown: Boolean, onClick: () -> Unit) {
    val t = LocalTokens.current
    AnimatedVisibility(shown, enter = fadeIn(Springs.layout()), exit = fadeOut(Springs.feedback())) {
        Box(
            Modifier.padding(Space.xl).press(stringResource(R.string.open_panel), onClick = onClick).size(56.dp)
                .clip(CircleShape).background(t.overlay).border(1.dp, t.line, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Icon(R.drawable.s_keyboard, t.accent.fg, 24.dp) }
    }
}

/** Everything that stands between the hand and the PC: connecting, a PIN, a failure, a choice. */
@Composable
fun RemoteOverlay(
    session: RemoteSession, over: Over?, quality: Int,
    onQuality: (Int) -> Unit, onGuide: () -> Unit, onTerminal: () -> Unit, onDone: () -> Unit, onLeave: () -> Unit,
) {
    val phase = session.phase
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f))
            .clickable(remember { MutableInteractionSource() }, indication = null) { if (phase == Phase.Live) onDone() },
        contentAlignment = if (phase == Phase.Live && over == Over.More) Alignment.BottomCenter else Alignment.Center,
    ) {
        when {
            phase != Phase.Live -> NotLive(session, onLeave)
            over == Over.Guide -> Sheet(stringResource(R.string.gestures_title)) {
                Gestures(gestureRows())
                Button(stringResource(R.string.got_it), Modifier.fillMaxWidth().padding(top = Space.m), ButtonKind.PRIMARY, onClick = onDone)
            }
            over == Over.More -> MoreSheet(quality, onQuality, onGuide, onTerminal, onLeave)
        }
    }
}

/** What there is instead of the PC while it isn't there: a wait, its PIN, or why not. */
@Composable
fun NotLive(session: RemoteSession, onLeave: () -> Unit) = when (val phase = session.phase) {
    is Phase.NeedsPin -> PinSheet(session, phase.said, onLeave)
    is Phase.Failed -> FailedSheet(session, phase, onLeave)
    Phase.Connecting, is Phase.Reconnecting -> Waiting(session, phase, onLeave)
    Phase.Live -> {}
}

@Composable
private fun Waiting(session: RemoteSession, phase: Phase, onLeave: () -> Unit) {
    val t = LocalTokens.current
    // a quick connection shows no words that nobody could read
    var slow by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(500); slow = true }
    // the words have a ground of their own: what is behind them is a screen, or a terminal's text
    val shape = RoundedCornerShape(Radius.xl)
    val ground = if (slow) Modifier.clip(shape).background(t.stage).border(1.dp, t.line, shape) else Modifier
    Column(ground.padding(Space.xxl), Arrangement.spacedBy(Space.xl), Alignment.CenterHorizontally) {
        Turning()
        if (slow) {
            Label(
                if (phase is Phase.Reconnecting) stringResource(R.string.reconnecting, session.name)
                else stringResource(R.string.connecting_to, session.name),
                Type.reading, t.ink,
            )
            Button(stringResource(R.string.leave), onClick = onLeave)
        }
    }
}

/** s-style's orb while it works: a turning three quarters of a ring. */
@Composable
private fun Turning() {
    val t = LocalTokens.current
    val turn by rememberInfiniteTransition(label = "turn")
        .animateFloat(0f, 360f, infiniteRepeatable(tween(1100, easing = LinearEasing)), label = "turn")
    Canvas(Modifier.size(40.dp)) {
        drawArc(t.accent.fill, turn, 270f, false, style = Stroke(2.5.dp.toPx(), cap = StrokeCap.Round))
    }
}

@Composable
private fun PinSheet(session: RemoteSession, said: String?, onLeave: () -> Unit) =
    Sheet(stringResource(R.string.pin_title, session.name)) {
        val t = LocalTokens.current
        var pin by remember(said) { mutableStateOf("") }
        val focus = remember { FocusRequester() }
        val keyboard = LocalSoftwareKeyboardController.current
        // a PC on the same Wi-Fi asks before this window has the focus, and Android ignores the keyboard until then
        val ready = LocalWindowInfo.current.isWindowFocused
        LaunchedEffect(said, ready) {
            if (!ready) return@LaunchedEffect
            focus.requestFocus()
            delay(100) // the field's own focus takes a moment too
            keyboard?.show()
        }
        val go = { if (pin.length >= 4) session.tryAgain(pin) }
        Label(
            when {
                said == null -> stringResource(if (session.terminal) R.string.pin_terminal else R.string.pin_where)
                said.contains("attempts") -> stringResource(R.string.pin_locked, said.replaceFirstChar(Char::uppercase))
                else -> stringResource(R.string.pin_wrong)
            },
            Type.reading, if (said == null) t.ink2 else t.bad.fg,
        )
        Field(
            stringResource(R.string.pin_hint), pin, { pin = it.filter(Char::isDigit) }, Modifier.focusRequester(focus), Type.title.copy(fontFamily = Mono),
            KeyboardOptions(keyboardType = KeyboardType.NumberPassword, imeAction = ImeAction.Go), go, PasswordVisualTransformation(),
        )
        Row(Modifier.padding(top = Space.m), Arrangement.spacedBy(Space.m)) {
            Button(stringResource(R.string.leave), Modifier.weight(1f), onClick = onLeave)
            Button(stringResource(R.string.connect), Modifier.weight(1f), ButtonKind.PRIMARY, pin.length >= 4) { go() }
        }
    }

@Composable
private fun FailedSheet(session: RemoteSession, phase: Phase.Failed, onLeave: () -> Unit) =
    Sheet(stringResource(R.string.failed_title, session.name)) {
        val t = LocalTokens.current
        val why = when (phase.trouble) {
            Trouble.REFUSED -> stringResource(R.string.trouble_refused)
            Trouble.SILENT -> stringResource(R.string.trouble_silent)
            Trouble.UNKNOWN_NAME -> stringResource(R.string.trouble_name, session.host)
            Trouble.NO_ROUTE -> stringResource(R.string.trouble_route)
            Trouble.OLD_HOST -> stringResource(R.string.trouble_old_host)
            Trouble.NOT_S_VIEWER -> stringResource(R.string.trouble_other)
            Trouble.ENDED -> stringResource(R.string.trouble_ended)
            Trouble.SAID -> phase.said.orEmpty().replaceFirstChar(Char::uppercase)
        }
        Label(why, Type.reading, t.ink2)
        Label("${session.host}:${session.port}", Type.small.copy(fontFamily = Mono), t.ink3)
        Row(Modifier.padding(top = Space.m), Arrangement.spacedBy(Space.m)) {
            Button(stringResource(R.string.leave), Modifier.weight(1f), onClick = onLeave)
            Button(stringResource(R.string.try_again), Modifier.weight(1f), ButtonKind.PRIMARY) { session.tryAgain() }
        }
    }

@Composable
private fun MoreSheet(quality: Int, onQuality: (Int) -> Unit, onGuide: () -> Unit, onTerminal: () -> Unit, onLeave: () -> Unit) =
    Sheet(stringResource(R.string.quality)) {
        val rows = listOf(
            R.string.quality_smooth to R.string.quality_smooth_sub, R.string.quality_balanced to R.string.quality_balanced_sub,
            R.string.quality_sharp to R.string.quality_sharp_sub, R.string.quality_saver to R.string.quality_saver_sub,
        )
        Choices(rows) { row, place ->
            val i = rows.indexOf(row)
            Choice(stringResource(row.first), stringResource(row.second), i == quality, place) { onQuality(i) }
        }
        Button(stringResource(R.string.open_terminal), Modifier.fillMaxWidth().padding(top = Space.m), onClick = onTerminal)
        Row(Modifier, Arrangement.spacedBy(Space.m)) {
            Button(stringResource(R.string.gestures_title), Modifier.weight(1f), onClick = onGuide)
            Button(stringResource(R.string.disconnect), Modifier.weight(1f), ButtonKind.DANGER, onClick = onLeave)
        }
    }
