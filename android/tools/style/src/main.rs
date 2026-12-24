//! The phone app's look, from s-style (the S-apps' shared look).
//!
//! `cargo run --manifest-path android/tools/style/Cargo.toml` writes the files [`outputs`] lists;
//! `-- --check` writes nothing and exits 1 if one of them is out of date. No colour is decided and
//! no icon drawn here: change s-style and run this again.

use std::path::Path;

use egui::{pos2, Color32, Rect, Shape, Stroke};
use s_style::icons::Icon;
use s_style::motion::Spring;
use s_style::tokens::{radius, role, space, Role, Tone, Weight};
use s_style::{brand, icons, Theme, PRESETS};

/// The look a new install starts with: the desktop apps' own default.
const DEFAULT: &str = "neon";

const ICONS: &[(&str, Icon)] = &[
    ("keyboard", Icon::Keyboard),
    ("sliders", Icon::Sliders),
    ("plus", Icon::Plus),
    ("close", Icon::Close),
    ("chevron_right", Icon::ChevronRight),
    ("question", Icon::Question),
    ("palette", Icon::Palette),
    ("play", Icon::Play),
    ("check", Icon::Check),
    ("arrow_up", Icon::ArrowUp),
    ("arrow_down", Icon::ArrowDown),
    ("arrow_left", Icon::ArrowLeft),
    ("arrow_right", Icon::ArrowRight),
    ("terminal", Icon::Terminal),
    ("sparkle", Icon::Sparkle),
    ("folder", Icon::Folder),
];

const FONTS: &[(&str, &str)] = &[
    ("Inter-Regular.ttf", "inter_regular.ttf"),
    ("Inter-Medium.ttf", "inter_medium.ttf"),
    ("Inter-SemiBold.ttf", "inter_semibold.ttf"),
    ("JetBrainsMono-Regular.ttf", "jetbrains_mono.ttf"),
    ("RedHatDisplay-Bold.otf", "red_hat_display_bold.otf"),
];

/// egui's tints are premultiplied and blend in gamma space, as Compose blends, so they are
/// unmultiplied there too (`to_srgba_unmultiplied` would do it in linear light).
fn straight(c: Color32) -> [u8; 4] {
    let a = c.a() as u32;
    let un = |x: u8| if a == 0 { 0 } else { ((x as u32 * 255 + a / 2) / a).min(255) as u8 };
    [c.a(), un(c.r()), un(c.g()), un(c.b())]
}

fn kt(c: Color32) -> String {
    let [a, r, g, b] = straight(c);
    format!("Color(0x{a:02X}{r:02X}{g:02X}{b:02X})")
}

fn rgb(c: s_style::theme::Rgb) -> String {
    kt(Color32::from_rgb(c.r, c.g, c.b))
}

fn hex(c: Color32) -> String {
    let [_, r, g, b] = straight(c);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn kt_tone(t: &Tone) -> String {
    format!("Tone(fill = {}, on = {}, fg = {}, soft = {})", kt(t.fill), kt(t.on), kt(t.fg), kt(t.soft))
}

fn kt_theme(id: &str, name: &str) -> String {
    let t = Theme::preset(id);
    let (s, i, l, n) = (&t.surface, &t.ink, &t.line, &t.tone);
    let rows = [
        format!("id = \"{id}\", name = \"{name}\","),
        format!("window = {}, stage = {}, sunk = {},", kt(s.window), kt(s.stage), kt(s.sunk)),
        format!("raised = {}, overlay = {},", kt(s.raised), kt(s.overlay)),
        format!("hover = {}, pressed = {}, selected = {},", kt(s.hover), kt(s.pressed), kt(s.selected)),
        format!("ink = {}, ink2 = {},", kt(i.primary), kt(i.secondary)),
        format!("ink3 = {}, inkOff = {},", kt(i.tertiary), kt(i.disabled)),
        format!("line = {}, lineStrong = {}, focus = {},", kt(l.subtle), kt(l.strong), kt(l.focus)),
        format!("accent = {},", kt_tone(&n.accent)),
        format!("good = {},", kt_tone(&n.good)),
        format!("warning = {},", kt_tone(&n.warning)),
        format!("bad = {},", kt_tone(&n.bad)),
        format!("markFrom = {}, markTo = {},", kt(t.accent), kt(t.accent2)),
        format!("term = Shell(ground = {}, ink = {}, cursor = {}, palette = listOf(", rgb(t.bg), rgb(t.fg), rgb(t.cursor)),
        format!("    {},", t.palette[..8].iter().map(|c| rgb(*c)).collect::<Vec<_>>().join(", ")),
        format!("    {},", t.palette[8..].iter().map(|c| rgb(*c)).collect::<Vec<_>>().join(", ")),
        ")),".to_string(),
    ];
    let body: String = rows.iter().map(|r| format!("        {r}\n")).collect();
    format!("    Tokens(\n{body}    ),\n")
}

/// s-style's sizes are for a desktop at arm's length. On a phone the interface's sizes are an eighth
/// larger; the display sizes stay, since the screen is narrow.
fn phone(size: f32, x: f32) -> f32 {
    let k = if size < 20.0 { 1.125 } else { 1.0 };
    (x * k * 2.0).round() / 2.0
}

fn kt_role(name: &str, r: &Role) -> String {
    let (family, weight) = match r.weight {
        Weight::Regular => ("Inter", "Normal"),
        Weight::Medium => ("Inter", "Medium"),
        Weight::SemiBold => ("Inter", "SemiBold"),
        Weight::Display => ("Display", "Bold"),
    };
    format!(
        "    val {} = TextStyle(\n        fontFamily = {family}, fontWeight = FontWeight.{weight},\n        fontSize = {}.sp, lineHeight = {}.sp, letterSpacing = {:.2}.sp,\n    )\n",
        name.to_lowercase(), phone(r.size, r.size), phone(r.size, r.line), r.tracking,
    )
}


fn tokens_kt() -> String {
    let mut o = String::from(
        "// Written by android/tools/style from the s-style crate: run it again, don't edit.\n\
         package com.sebparoc.sviewer.ui\n\n\
         import androidx.compose.animation.core.SpringSpec\n\
         import androidx.compose.animation.core.spring\n\
         import androidx.compose.runtime.Immutable\n\
         import androidx.compose.ui.graphics.Color\n\
         import androidx.compose.ui.text.TextStyle\n\
         import androidx.compose.ui.text.font.Font\n\
         import androidx.compose.ui.text.font.FontFamily\n\
         import androidx.compose.ui.text.font.FontWeight\n\
         import androidx.compose.ui.unit.dp\n\
         import androidx.compose.ui.unit.sp\n\
         import com.sebparoc.sviewer.R\n\n\
         /** A colour with a meaning: as a fill, the ink on that fill, as text, and as a tint. */\n\
         @Immutable\n\
         data class Tone(val fill: Color, val on: Color, val fg: Color, val soft: Color)\n\n\
         /** A terminal's colours, as S-term has them: the ground, plain text, the cursor and the 16 of the palette. */\n\
         @Immutable\n\
         data class Shell(val ground: Color, val ink: Color, val cursor: Color, val palette: List<Color>)\n\n\
         /** One of s-style's themes. Surfaces by height, inks by importance (7, 5.5 and 4.5:1). */\n\
         @Immutable\n\
         data class Tokens(\n\
         \x20   val id: String, val name: String,\n\
         \x20   /** The frame, the one lighter sheet that holds the work, and what is cut into it. */\n\
         \x20   val window: Color, val stage: Color, val sunk: Color,\n\
         \x20   /** Cards and controls; what floats. */\n\
         \x20   val raised: Color, val overlay: Color,\n\
         \x20   val hover: Color, val pressed: Color, val selected: Color,\n\
         \x20   val ink: Color, val ink2: Color, val ink3: Color, val inkOff: Color,\n\
         \x20   val line: Color, val lineStrong: Color, val focus: Color,\n\
         \x20   val accent: Tone, val good: Tone, val warning: Tone, val bad: Tone,\n\
         \x20   /** The scorpion mark's gradient. */\n\
         \x20   val markFrom: Color, val markTo: Color,\n\
         \x20   val term: Shell,\n\
         )\n\n",
    );
    o += &format!("const val DEFAULT_THEME = \"{DEFAULT}\"\n\nval Themes: List<Tokens> = listOf(\n");
    for (id, name) in PRESETS {
        o += &kt_theme(id, name);
    }
    o += ")\n\n";
    o += "val Inter = FontFamily(\n    Font(R.font.inter_regular, FontWeight.Normal),\n    Font(R.font.inter_medium, FontWeight.Medium),\n    Font(R.font.inter_semibold, FontWeight.SemiBold),\n)\n";
    o += "val Display = FontFamily(Font(R.font.red_hat_display_bold, FontWeight.Bold))\n";
    o += "val Mono = FontFamily(Font(R.font.jetbrains_mono, FontWeight.Normal))\n\n";
    o += "/** Text roles: Red Hat Display for what a screen says first, Inter for the interface. */\nobject Type {\n";
    for (name, r) in role::ALL {
        o += &kt_role(name, r);
    }
    o += "}\n\nobject Space {\n";
    for (n, v) in [("xxs", space::XXS), ("xs", space::XS), ("s", space::S), ("m", space::M), ("l", space::L), ("xl", space::XL), ("xxl", space::XXL), ("xxxl", space::XXXL), ("section", space::SECTION)] {
        o += &format!("    val {n} = {v}.dp\n");
    }
    o += "}\n\nobject Radius {\n";
    for (n, v) in [("xs", radius::XS), ("s", radius::S), ("m", radius::M), ("l", radius::L), ("xl", radius::XL)] {
        o += &format!("    val {n} = {v}.dp\n");
    }
    o += "}\n\n/** s-style's springs, as Compose describes them: stiffness (2π / response)². */\nobject Springs {\n";
    for (n, s) in [("feedback", Spring::FEEDBACK), ("select", Spring::SELECT), ("layout", Spring::LAYOUT), ("grow", Spring::GROW)] {
        let w = std::f32::consts::TAU / s.response;
        o += &format!("    fun <T> {n}(): SpringSpec<T> = spring(dampingRatio = {}f, stiffness = {:.0}f)\n", s.damping, w * w);
    }
    o += "}\n";
    o
}

/// The colours Android reads outside Compose: the window before the app draws, and the launcher icon.
fn colors_xml() -> String {
    let t = Theme::preset(DEFAULT);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Written by android/tools/style from the s-style crate: run it again, don't edit. -->\n<resources>\n    <color name=\"window\">{}</color>\n    <color name=\"ic_launcher_background\">{}</color>\n    <color name=\"ic_launcher_accent\">{}</color>\n    <color name=\"ic_launcher_ink\">{}</color>\n</resources>\n",
        hex(t.surface.window), hex(t.surface.stage), hex(t.tone.accent.fill), hex(t.ink.primary),
    )
}

/// What s-style paints for an icon on its 16 x 16 grid, as a VectorDrawable tinted where it is used.
fn icon_xml(icon: Icon) -> Result<String, String> {
    let ctx = egui::Context::default();
    let out = ctx.run(egui::RawInput::default(), |ctx| {
        let p = ctx.layer_painter(egui::LayerId::background());
        icons::draw(&p, icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(16.0, 16.0)), Color32::WHITE);
    });
    let mut paths = String::new();
    for s in &out.shapes {
        shape(&s.shape, &mut paths)?;
    }
    if paths.is_empty() {
        return Err(format!("{icon:?} draws nothing"));
    }
    Ok(format!(
        "<!-- Written by android/tools/style from s-style's Icon::{icon:?}: run it again, don't edit. -->\n<vector xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    android:width=\"24dp\" android:height=\"24dp\"\n    android:viewportWidth=\"16\" android:viewportHeight=\"16\">\n{paths}</vector>\n"
    ))
}

fn n(x: f32) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn path(d: String, fill: Color32, stroke: Stroke, out: &mut String) {
    *out += &format!("    <path android:pathData=\"{d}\"");
    let paint = |c: Color32| {
        let [a, r, g, b] = straight(c);
        format!("#{a:02X}{r:02X}{g:02X}{b:02X}")
    };
    if fill != Color32::TRANSPARENT {
        *out += &format!("\n        android:fillColor=\"{}\"", paint(fill));
    }
    if stroke.width > 0.0 && stroke.color != Color32::TRANSPARENT {
        *out += &format!(
            "\n        android:strokeColor=\"{}\" android:strokeWidth=\"{}\"\n        android:strokeLineCap=\"round\" android:strokeLineJoin=\"round\"",
            paint(stroke.color), n(stroke.width),
        );
    }
    *out += " />\n";
}

fn shape(s: &Shape, out: &mut String) -> Result<(), String> {
    let solid = |c: &egui::epaint::ColorMode| match c {
        egui::epaint::ColorMode::Solid(c) => Ok(*c),
        _ => Err("an icon stroke that isn't one colour".to_string()),
    };
    match s {
        Shape::Noop => {}
        Shape::Vec(v) => v.iter().try_for_each(|s| shape(s, out))?,
        Shape::LineSegment { points: [a, b], stroke } => {
            let st = Stroke::new(stroke.width, solid(&stroke.color)?);
            path(format!("M{},{}L{},{}", n(a.x), n(a.y), n(b.x), n(b.y)), Color32::TRANSPARENT, st, out);
        }
        Shape::Path(p) => {
            let mut d = String::new();
            for (i, q) in p.points.iter().enumerate() {
                d += &format!("{}{},{}", if i == 0 { "M" } else { "L" }, n(q.x), n(q.y));
            }
            if p.closed {
                d += "Z";
            }
            path(d, p.fill, Stroke::new(p.stroke.width, solid(&p.stroke.color)?), out);
        }
        Shape::Circle(c) => {
            let (x, y, r) = (c.center.x, c.center.y, c.radius);
            let d = format!("M{},{}a{r},{r} 0 1,0 {},0a{r},{r} 0 1,0 {},0Z", n(x - r), n(y), n(2.0 * r), n(-2.0 * r), r = n(r));
            path(d, c.fill, c.stroke, out);
        }
        Shape::Rect(q) => {
            let a = q.rect.min;
            let r = q.rounding.nw.min(q.rect.width() / 2.0).min(q.rect.height() / 2.0);
            let (w, h) = (n(q.rect.width() - 2.0 * r), n(q.rect.height() - 2.0 * r));
            let k = n(r);
            let d = format!("M{},{}h{w}a{k},{k} 0 0,1 {k},{k}v{h}a{k},{k} 0 0,1 -{k},{k}h-{w}a{k},{k} 0 0,1 -{k},-{k}v-{h}a{k},{k} 0 0,1 {k},-{k}Z", n(a.x + r), n(a.y));
            path(d, q.fill, q.stroke, out);
        }
        other => return Err(format!("an icon shape this tool can't write: {other:?}")),
    }
    Ok(())
}

/// The scorpion mark, white: it is tinted where it is drawn.
fn mark_png() -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 256, 256);
    e.set_color(png::ColorType::GrayscaleAlpha);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::Best);
    let data: Vec<u8> = brand::GLYPH_256.chunks_exact(4).flat_map(|p| [255, p[3]]).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| e.to_string())?;
    Ok(out)
}

fn outputs(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut v = vec![
        ("java/com/sebparoc/sviewer/ui/Tokens.kt".to_string(), tokens_kt().into_bytes()),
        ("res/values/colors.xml".to_string(), colors_xml().into_bytes()),
        ("res/drawable-nodpi/mark.png".to_string(), mark_png()?),
    ];
    for (name, icon) in ICONS {
        v.push((format!("res/drawable/s_{name}.xml"), icon_xml(*icon)?.into_bytes()));
    }
    // the fonts as they are: Red Hat Display's licence reserves its name for unchanged copies
    let fonts = root.join("../../s-style/assets/fonts");
    for (from, to) in FONTS {
        let p = fonts.join(from);
        v.push((format!("res/font/{to}"), std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?));
    }
    for name in ["Inter-LICENSE.txt", "JetBrainsMono-OFL.txt", "RedHatDisplay-OFL.txt"] {
        let p = fonts.join(name);
        v.push((format!("assets/licenses/{name}"), std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?));
    }
    Ok(v)
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let android = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run = || -> Result<usize, String> {
        let mut stale = 0;
        for (name, bytes) in outputs(&android)? {
            let path = android.join("app/src/main").join(&name);
            if std::fs::read(&path).ok().as_deref() == Some(&bytes[..]) {
                continue;
            }
            stale += 1;
            if check {
                eprintln!("{name} is out of date");
                continue;
            }
            std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&path, bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
            eprintln!("wrote {name}");
        }
        Ok(stale)
    };
    match run() {
        Ok(stale) if check && stale > 0 => std::process::exit(1),
        Ok(_) => {}
        Err(e) => {
            eprintln!("s-viewer-style: {e}");
            std::process::exit(2);
        }
    }
}
