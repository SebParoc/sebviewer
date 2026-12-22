// Written by android/tools/style from the s-style crate: run it again, don't edit.
package com.sebparoc.sebviewer.ui

import androidx.compose.animation.core.SpringSpec
import androidx.compose.animation.core.spring
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sebparoc.sebviewer.R

/** A colour with a meaning: as a fill, the ink on that fill, as text, and as a tint. */
@Immutable
data class Tone(val fill: Color, val on: Color, val fg: Color, val soft: Color)

/** One of s-style's themes. Surfaces by height, inks by importance (7, 5.5 and 4.5:1). */
@Immutable
data class Tokens(
    val id: String, val name: String,
    /** The frame, the one lighter sheet that holds the work, and what is cut into it. */
    val window: Color, val stage: Color, val sunk: Color,
    /** Cards and controls; what floats. */
    val raised: Color, val overlay: Color,
    val hover: Color, val pressed: Color, val selected: Color,
    val ink: Color, val ink2: Color, val ink3: Color, val inkOff: Color,
    val line: Color, val lineStrong: Color, val focus: Color,
    val accent: Tone, val good: Tone, val warning: Tone, val bad: Tone,
    /** The scorpion mark's gradient. */
    val markFrom: Color, val markTo: Color,
)

const val DEFAULT_THEME = "neon"

val Themes: List<Tokens> = listOf(
    Tokens(
        id = "neon", name = "Neon",
        window = Color(0xFF0B0D14), stage = Color(0xFF151821), sunk = Color(0xFF090B10),
        raised = Color(0xFF1D202A), overlay = Color(0xFF252834),
        hover = Color(0xFF2D303B), pressed = Color(0xFF353944), selected = Color(0xFF302B44),
        ink = Color(0xFFDBE2F9), ink2 = Color(0xFFA2A8B7),
        ink3 = Color(0xFF9297A6), inkOff = Color(0xFF595D6B),
        line = Color(0xFF22252F), lineStrong = Color(0xFF6D717D), focus = Color(0xFFBB9AF7),
        accent = Tone(fill = Color(0xFFBB9AF7), on = Color(0xFF0B0D14), fg = Color(0xFFBB9AF7), soft = Color(0x29BB9BF9)),
        good = Tone(fill = Color(0xFFC3E88D), on = Color(0xFF0B0D14), fg = Color(0xFFC3E88D), soft = Color(0x29C1E68F)),
        warning = Tone(fill = Color(0xFFFFCB6B), on = Color(0xFF0B0D14), fg = Color(0xFFFFCB6B), soft = Color(0x29FFC76A)),
        bad = Tone(fill = Color(0xFFFF5370), on = Color(0xFF0B0D14), fg = Color(0xFFFF677C), soft = Color(0x1FFF526B)),
        markFrom = Color(0xFFBB9AF7), markTo = Color(0xFF7DCFFF),
    ),
    Tokens(
        id = "midnight", name = "Midnight",
        window = Color(0xFF0A0C12), stage = Color(0xFF13161B), sunk = Color(0xFF080A0E),
        raised = Color(0xFF1A1D22), overlay = Color(0xFF222529),
        hover = Color(0xFF292D32), pressed = Color(0xFF32353B), selected = Color(0xFF1B3243),
        ink = Color(0xFFD5D4D0), ink2 = Color(0xFFA1A4A7),
        ink3 = Color(0xFF919397), inkOff = Color(0xFF585A5D),
        line = Color(0xFF1F2126), lineStrong = Color(0xFF6B6E74), focus = Color(0xFF59C2FF),
        accent = Tone(fill = Color(0xFF59C2FF), on = Color(0xFF0A0C12), fg = Color(0xFF59C2FF), soft = Color(0x2957C1FF)),
        good = Tone(fill = Color(0xFFAAD94C), on = Color(0xFF0A0C12), fg = Color(0xFFAAD94C), soft = Color(0x29A8DA4B)),
        warning = Tone(fill = Color(0xFFFFB454), on = Color(0xFF0A0C12), fg = Color(0xFFFFB454), soft = Color(0x29FFB451)),
        bad = Tone(fill = Color(0xFFF07178), on = Color(0xFF0A0C12), fg = Color(0xFFF07178), soft = Color(0x1AEB6C76)),
        markFrom = Color(0xFF59C2FF), markTo = Color(0xFF95E6CB),
    ),
    Tokens(
        id = "ember", name = "Ember",
        window = Color(0xFF120F0D), stage = Color(0xFF1D1A18), sunk = Color(0xFF0E0C0B),
        raised = Color(0xFF262220), overlay = Color(0xFF2F2B28),
        hover = Color(0xFF363230), pressed = Color(0xFF3F3B39), selected = Color(0xFF3B251D),
        ink = Color(0xFFEFE8E2), ink2 = Color(0xFFAFAAA5),
        ink3 = Color(0xFF9E9A95), inkOff = Color(0xFF635F5A),
        line = Color(0xFF2B2724), lineStrong = Color(0xFF787470), focus = Color(0xFFD97757),
        accent = Tone(fill = Color(0xFFD97757), on = Color(0xFF120F0D), fg = Color(0xFFE88564), soft = Color(0x1FD67352)),
        good = Tone(fill = Color(0xFFA9C47F), on = Color(0xFF120F0D), fg = Color(0xFFA9C47F), soft = Color(0x29A8C17C)),
        warning = Tone(fill = Color(0xFFE8B45A), on = Color(0xFF120F0D), fg = Color(0xFFE8B45A), soft = Color(0x29E6B457)),
        bad = Tone(fill = Color(0xFFE3617C), on = Color(0xFF120F0D), fg = Color(0xFFF8748D), soft = Color(0x1FDE637B)),
        markFrom = Color(0xFFD97757), markTo = Color(0xFFF2C48D),
    ),
    Tokens(
        id = "aurora", name = "Aurora",
        window = Color(0xFF0A1112), stage = Color(0xFF141C1E), sunk = Color(0xFF080D0F),
        raised = Color(0xFF1B2526), overlay = Color(0xFF242E2F),
        hover = Color(0xFF2B3536), pressed = Color(0xFF343E3F), selected = Color(0xFF1C3E3B),
        ink = Color(0xFFDFEDEA), ink2 = Color(0xFFA1AEAD),
        ink3 = Color(0xFF909D9D), inkOff = Color(0xFF576362),
        line = Color(0xFF202A2B), lineStrong = Color(0xFF6B7778), focus = Color(0xFF5EEAD4),
        accent = Tone(fill = Color(0xFF5EEAD4), on = Color(0xFF0A1112), fg = Color(0xFF5EEAD4), soft = Color(0x295DE6D3)),
        good = Tone(fill = Color(0xFF99EC9C), on = Color(0xFF0A1112), fg = Color(0xFF99EC9C), soft = Color(0x2995EC9B)),
        warning = Tone(fill = Color(0xFFFCD34D), on = Color(0xFF0A1112), fg = Color(0xFFFCD34D), soft = Color(0x29F9D34B)),
        bad = Tone(fill = Color(0xFFFB7185), on = Color(0xFF0A1112), fg = Color(0xFFFB7185), soft = Color(0x1AF56C80)),
        markFrom = Color(0xFF5EEAD4), markTo = Color(0xFFA78BFA),
    ),
    Tokens(
        id = "graphite", name = "Graphite",
        window = Color(0xFF0F1011), stage = Color(0xFF1A1B1C), sunk = Color(0xFF0C0D0D),
        raised = Color(0xFF222223), overlay = Color(0xFF2A2B2C),
        hover = Color(0xFF323233), pressed = Color(0xFF3B3B3C), selected = Color(0xFF293241),
        ink = Color(0xFFE3E3E3), ink2 = Color(0xFFA9AAAB),
        ink3 = Color(0xFF989A9B), inkOff = Color(0xFF5E5F60),
        line = Color(0xFF262728), lineStrong = Color(0xFF727475), focus = Color(0xFF8AB4F8),
        accent = Tone(fill = Color(0xFF8AB4F8), on = Color(0xFF0F1011), fg = Color(0xFF8AB4F8), soft = Color(0x2989B4F9)),
        good = Tone(fill = Color(0xFF7AD1A8), on = Color(0xFF0F1011), fg = Color(0xFF7AD1A8), soft = Color(0x297CCDA8)),
        warning = Tone(fill = Color(0xFFFDD663), on = Color(0xFF0F1011), fg = Color(0xFFFDD663), soft = Color(0x29F9D364)),
        bad = Tone(fill = Color(0xFFF28B82), on = Color(0xFF0F1011), fg = Color(0xFFF28B82), soft = Color(0x24F18780)),
        markFrom = Color(0xFF8AB4F8), markTo = Color(0xFFC58AF9),
    ),
    Tokens(
        id = "atelier", name = "Atelier",
        window = Color(0xFF191210), stage = Color(0xFF261F1B), sunk = Color(0xFF140F0D),
        raised = Color(0xFF2F2723), overlay = Color(0xFF38312C),
        hover = Color(0xFF403733), pressed = Color(0xFF49403C), selected = Color(0xFF492E26),
        ink = Color(0xFFF9F1E7), ink2 = Color(0xFFBBB1AB),
        ink3 = Color(0xFFAAA09A), inkOff = Color(0xFF6D645E),
        line = Color(0xFF342C28), lineStrong = Color(0xFF827974), focus = Color(0xFFFF9177),
        accent = Tone(fill = Color(0xFFFF9177), on = Color(0xFF191210), fg = Color(0xFFFF9177), soft = Color(0x24FF8E78)),
        good = Tone(fill = Color(0xFF75DAC0), on = Color(0xFF191210), fg = Color(0xFF75DAC0), soft = Color(0x2976DAC1)),
        warning = Tone(fill = Color(0xFFF1BE58), on = Color(0xFF191210), fg = Color(0xFFF1BE58), soft = Color(0x29F3BB57)),
        bad = Tone(fill = Color(0xFFEA7377), on = Color(0xFF191210), fg = Color(0xFFFD8487), soft = Color(0x1FE67373)),
        markFrom = Color(0xFFFF9177), markTo = Color(0xFF75DAC0),
    ),
    Tokens(
        id = "full-moon", name = "Full Moon",
        window = Color(0xFF0C0C0D), stage = Color(0xFF171718), sunk = Color(0xFF0A0A0B),
        raised = Color(0xFF1F1F20), overlay = Color(0xFF282829),
        hover = Color(0xFF2F2F30), pressed = Color(0xFF383839), selected = Color(0xFF3B3B3C),
        ink = Color(0xFFE4E4E4), ink2 = Color(0xFFA6A6A8),
        ink3 = Color(0xFF959697), inkOff = Color(0xFF5C5C5D),
        line = Color(0xFF242425), lineStrong = Color(0xFF707172), focus = Color(0xFFF0F0F0),
        accent = Tone(fill = Color(0xFFF0F0F0), on = Color(0xFF0C0C0D), fg = Color(0xFFF0F0F0), soft = Color(0x29ECECEC)),
        good = Tone(fill = Color(0xFF8FCF94), on = Color(0xFF0C0C0D), fg = Color(0xFF8FCF94), soft = Color(0x298FCD95)),
        warning = Tone(fill = Color(0xFFF0C374), on = Color(0xFF0C0C0D), fg = Color(0xFFF0C374), soft = Color(0x29ECC176)),
        bad = Tone(fill = Color(0xFFE07A7A), on = Color(0xFF0C0C0D), fg = Color(0xFFE67F7F), soft = Color(0x1FDE7B7B)),
        markFrom = Color(0xFFF0F0F0), markTo = Color(0xFFA8A8A8),
    ),
)

val Inter = FontFamily(
    Font(R.font.inter_regular, FontWeight.Normal),
    Font(R.font.inter_medium, FontWeight.Medium),
    Font(R.font.inter_semibold, FontWeight.SemiBold),
)
val Display = FontFamily(Font(R.font.red_hat_display_bold, FontWeight.Bold))
val Mono = FontFamily(Font(R.font.jetbrains_mono, FontWeight.Normal))

/** Text roles: Red Hat Display for what a screen says first, Inter for the interface. */
object Type {
    val caption = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.Medium,
        fontSize = 12.5.sp, lineHeight = 16.sp, letterSpacing = 0.00.sp,
    )
    val overline = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.SemiBold,
        fontSize = 12.5.sp, lineHeight = 18.sp, letterSpacing = 0.60.sp,
    )
    val small = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.Normal,
        fontSize = 14.sp, lineHeight = 19.sp, letterSpacing = 0.00.sp,
    )
    val body = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.Medium,
        fontSize = 14.5.sp, lineHeight = 20.5.sp, letterSpacing = 0.00.sp,
    )
    val reading = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.Normal,
        fontSize = 16.sp, lineHeight = 23.5.sp, letterSpacing = 0.00.sp,
    )
    val heading = TextStyle(
        fontFamily = Inter, fontWeight = FontWeight.SemiBold,
        fontSize = 17.sp, lineHeight = 25.sp, letterSpacing = -0.10.sp,
    )
    val name = TextStyle(
        fontFamily = Display, fontWeight = FontWeight.Bold,
        fontSize = 19.sp, lineHeight = 27.sp, letterSpacing = -0.10.sp,
    )
    val title = TextStyle(
        fontFamily = Display, fontWeight = FontWeight.Bold,
        fontSize = 22.sp, lineHeight = 28.sp, letterSpacing = -0.20.sp,
    )
    val headline = TextStyle(
        fontFamily = Display, fontWeight = FontWeight.Bold,
        fontSize = 28.sp, lineHeight = 34.sp, letterSpacing = -0.20.sp,
    )
    val display = TextStyle(
        fontFamily = Display, fontWeight = FontWeight.Bold,
        fontSize = 34.sp, lineHeight = 40.sp, letterSpacing = -0.50.sp,
    )
}

object Space {
    val xxs = 2.dp
    val xs = 4.dp
    val s = 6.dp
    val m = 8.dp
    val l = 12.dp
    val xl = 16.dp
    val xxl = 24.dp
    val xxxl = 32.dp
    val section = 48.dp
}

object Radius {
    val xs = 4.dp
    val s = 6.dp
    val m = 8.dp
    val l = 12.dp
    val xl = 14.dp
}

/** s-style's springs, as Compose describes them: stiffness (2π / response)². */
object Springs {
    fun <T> feedback(): SpringSpec<T> = spring(dampingRatio = 1f, stiffness = 2742f)
    fun <T> select(): SpringSpec<T> = spring(dampingRatio = 0.85f, stiffness = 439f)
    fun <T> layout(): SpringSpec<T> = spring(dampingRatio = 1f, stiffness = 342f)
    fun <T> grow(): SpringSpec<T> = spring(dampingRatio = 0.8f, stiffness = 322f)
}
