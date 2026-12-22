package com.sebparoc.sebviewer.ui

import android.view.HapticFeedbackConstants
import androidx.annotation.DrawableRes
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.sebparoc.sebviewer.R

val LocalTokens = staticCompositionLocalOf { Themes.first() }

/** The app's look: s-style's tokens for the theme with this [id]. */
@Composable
fun SebTheme(id: String, content: @Composable () -> Unit) {
    val tokens = Themes.find { it.id == id } ?: Themes.first { it.id == DEFAULT_THEME }
    CompositionLocalProvider(LocalTokens provides tokens, content = content)
}

@Composable
fun Label(
    text: String, style: TextStyle, color: Color, modifier: Modifier = Modifier,
    align: TextAlign = TextAlign.Unspecified, lines: Int = Int.MAX_VALUE,
) = BasicText(
    text, modifier, style.copy(color = color, textAlign = align),
    overflow = TextOverflow.Ellipsis, maxLines = lines,
)

@Composable
fun Icon(@DrawableRes id: Int, color: Color, size: Dp = 20.dp, modifier: Modifier = Modifier) =
    Image(painterResource(id), null, modifier.size(size), colorFilter = ColorFilter.tint(color))

/** The family's scorpion, in the theme's own two accents. */
@Composable
fun Mark(size: Dp, modifier: Modifier = Modifier) {
    val t = LocalTokens.current
    Image(
        painterResource(R.drawable.mark), null,
        modifier.size(size).graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
            drawContent()
            drawRect(Brush.linearGradient(listOf(t.markFrom, t.markTo)), blendMode = BlendMode.SrcIn)
        },
    )
}

/** What a finger does to anything it can press: it answers at once, dims a little, and ticks. */
@OptIn(ExperimentalFoundationApi::class)
fun Modifier.press(
    label: String? = null, role: Role = Role.Button, enabled: Boolean = true,
    onLongClick: (() -> Unit)? = null, onClick: () -> Unit,
): Modifier = composed {
    val touch = remember { MutableInteractionSource() }
    val pressed by touch.collectIsPressedAsState()
    val focused by touch.collectIsFocusedAsState()
    val dim by animateFloatAsState(if (pressed) 0.7f else 1f, Springs.feedback(), label = "press")
    val view = LocalView.current
    val focus = LocalTokens.current.focus
    this
        .graphicsLayer { alpha = dim }
        .then(if (focused) Modifier.border(2.dp, focus, RoundedCornerShape(Radius.m)) else Modifier)
        .then(if (label != null) Modifier.semantics { contentDescription = label } else Modifier)
        .combinedClickable(
            touch, indication = null, enabled = enabled, role = role,
            onLongClick = onLongClick?.let { { view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS); it() } },
        ) {
            view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            onClick()
        }
}

enum class ButtonKind { PRIMARY, PLAIN, DANGER }

/** A page's button. [ButtonKind.PRIMARY] is for the one next thing on a screen. */
@Composable
fun Button(
    text: String, modifier: Modifier = Modifier, kind: ButtonKind = ButtonKind.PLAIN,
    enabled: Boolean = true, onClick: () -> Unit,
) {
    val t = LocalTokens.current
    val fill = if (kind == ButtonKind.PRIMARY && enabled) t.accent.fill else t.overlay
    val ink = when {
        !enabled -> t.inkOff
        kind == ButtonKind.PRIMARY -> t.accent.on
        kind == ButtonKind.DANGER -> t.bad.fg
        else -> t.ink
    }
    Box(
        modifier.press(enabled = enabled, onClick = onClick).defaultMinSize(minHeight = 48.dp)
            .clip(RoundedCornerShape(Radius.l)).background(fill).padding(horizontal = Space.xl, vertical = Space.l),
        contentAlignment = Alignment.Center,
    ) { Label(text, Type.heading.copy(fontSize = Type.body.fontSize), ink, align = TextAlign.Center) }
}

@Composable
fun IconButton(@DrawableRes icon: Int, label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val t = LocalTokens.current
    Box(modifier.press(label, onClick = onClick).size(48.dp), contentAlignment = Alignment.Center) {
        Icon(icon, t.ink2, 22.dp)
    }
}

/** A text field cut into the sheet, its edge in the accent while it has the cursor. */
@Composable
fun Field(
    label: String, value: String, onChange: (String) -> Unit, modifier: Modifier = Modifier, style: TextStyle = Type.reading,
    keyboard: KeyboardOptions = KeyboardOptions.Default, onDone: () -> Unit = {},
    look: VisualTransformation = VisualTransformation.None,
) {
    val t = LocalTokens.current
    val touch = remember { MutableInteractionSource() }
    val focused by touch.collectIsFocusedAsState()
    val edge by animateColorAsState(if (focused) t.focus else t.lineStrong, Springs.feedback(), label = "edge")
    Column(modifier) {
        Label(label, Type.small, t.ink2)
        BasicTextField(
            value, onChange,
            Modifier.fillMaxWidth().padding(top = Space.s).semantics { contentDescription = label },
            textStyle = style.copy(color = t.ink), singleLine = true, cursorBrush = SolidColor(t.accent.fill),
            keyboardOptions = keyboard, keyboardActions = KeyboardActions(onAny = { onDone() }),
            visualTransformation = look, interactionSource = touch,
        ) { inner ->
            Box(
                Modifier.fillMaxWidth().height(50.dp).clip(RoundedCornerShape(Radius.m)).background(t.sunk)
                    .border(1.dp, edge, RoundedCornerShape(Radius.m)).padding(horizontal = Space.l),
                contentAlignment = Alignment.CenterStart,
            ) { inner() }
        }
    }
}

/** A row that can be chosen among others. */
@Composable
fun Choice(title: String, sub: String?, chosen: Boolean, modifier: Modifier, lead: @Composable (() -> Unit)? = null, onClick: () -> Unit) {
    val t = LocalTokens.current
    val fill by animateColorAsState(if (chosen) t.selected else t.raised, Springs.select(), label = "choice")
    Row(
        modifier.press(role = Role.RadioButton, onClick = onClick).clip(RoundedCornerShape(Radius.l))
            .background(fill).padding(horizontal = Space.xl, vertical = Space.l),
        horizontalArrangement = Arrangement.spacedBy(Space.l), verticalAlignment = Alignment.CenterVertically,
    ) {
        lead?.invoke()
        Column(Modifier.weight(1f)) {
            Label(title, Type.body, t.ink)
            if (sub != null) Label(sub, Type.small, t.ink2)
        }
        if (chosen) Icon(R.drawable.s_check, t.accent.fg)
    }
}

/** Choices one under the other; two by two on a turned phone, where a list would not fit. */
@Composable
fun <T> Choices(all: List<T>, one: @Composable (T, Modifier) -> Unit) {
    val columns = if (LocalConfiguration.current.screenHeightDp < 480) 2 else 1
    for (row in all.chunked(columns)) Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
        for (c in row) one(c, Modifier.weight(1f))
        if (row.size < columns) Box(Modifier.weight(1f))
    }
}

@Composable
fun Dot(color: Color, size: Dp = 8.dp) = Box(Modifier.size(size).clip(CircleShape).background(color))

/** A card over the work: a title, what it says, and what can be done. */
@Composable
fun Sheet(title: String, modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val t = LocalTokens.current
    val shape = RoundedCornerShape(Radius.xl)
    Column(
        // the empty handler keeps a tap on the card from reaching what is behind it
        modifier.padding(Space.m).widthIn(max = 480.dp).fillMaxWidth().clip(shape).background(t.stage)
            .border(1.dp, t.line, shape)
            .clickable(remember { MutableInteractionSource() }, indication = null) {}
            .verticalScroll(rememberScrollState()).padding(Space.xxl),
        verticalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        Label(title, Type.title, t.ink, Modifier.padding(bottom = Space.xs))
        content()
    }
}

/** The gestures, one to a line: what the hand does, and what the PC gets. */
@Composable
fun Gestures(rows: List<Pair<String, String>>) {
    val t = LocalTokens.current
    Column(verticalArrangement = Arrangement.spacedBy(Space.l)) {
        for ((hand, pc) in rows) Row(horizontalArrangement = Arrangement.spacedBy(Space.l)) {
            Label(hand, Type.body, t.ink, Modifier.weight(0.42f))
            Label(pc, Type.small, t.ink2, Modifier.weight(0.58f))
        }
    }
}
