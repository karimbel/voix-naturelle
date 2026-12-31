//! Couleurs, polices et icône.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, IconData, Margin,
    Stroke, TextStyle, Theme, Visuals, vec2,
};
use smooth_shapes::color;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    /// Fond du passage en cours de lecture.
    pub reading: Color32,
    pub error: Color32,
    /// Teinte des îlots, posée sur le papier peint flou, et son liseré.
    pub glass: Color32,
    pub rim: Color32,
    pub shadow: Color32,
    /// Tuiles, creux des onglets et plaque du choix en cours.
    pub card: Color32,
    pub well: Color32,
    pub raised: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn color(c: color::Color) -> Color32 {
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    Color32::from_rgba_unmultiplied(byte(c.r), byte(c.g), byte(c.b), byte(c.a))
}

pub const ACCENTS: [&str; 7] = ["Menthe", "Lavande", "Océan", "Corail", "Sakura", "Ambre", "Papier peint"];
/// Couleur tirée du papier peint, comme dans Smooth.
pub const WALLPAPER: usize = 6;

/// Une teinte par voix, indépendante de la couleur d’accentuation des commandes.
pub fn speaker_color(dark: bool, index: usize) -> Color32 {
    let colors = if dark {
        [0x80EBCD, 0xFFB88A, 0xDBADFF, 0x81DFED, 0xFFA8B8,
         0xB6BAFF, 0xDAE582, 0x9DE5A2, 0xFF9C87, 0xF5A5DF]
    } else {
        [0x086454, 0x913F0A, 0x71299C, 0x006170, 0x9F284A,
         0x403EAA, 0x645A00, 0x266623, 0xA43122, 0x8B287B]
    };
    rgb(colors[index])
}

/// La palette de Smooth, calculée à partir d'une seule couleur.
pub fn colors(dark: bool, accent: usize) -> Palette {
    let chosen = if accent >= WALLPAPER {
        crate::wallpaper::accent()
    } else if dark {
        color::rgb([0x69E1C1, 0xC2ABFF, 0x81C7FF, 0xFF9988, 0xFFA6D8, 0xFFD063][accent])
    } else {
        color::rgb([0x0B6B61, 0x6944AF, 0x0866A3, 0xAD4031, 0xA32B70, 0x905000][accent])
    };
    let s = color::Palette::new(dark, chosen, 0.74);
    Palette {
        canvas: color(s.solid),
        surface: color(s.solid),
        line: color(s.line),
        ink: color(s.text),
        muted: color(s.dim),
        control: color(s.track),
        control_hover: color(s.track.alpha(s.track.a * 1.8)),
        accent: color(s.accent),
        on_accent: color(s.on_accent),
        reading: rgb(if dark { 0x5C4A10 } else { 0xFFE59A }),
        error: color(s.bad),
        glass: color(s.tint.0.mix(s.tint.1, 0.5)),
        rim: color(s.rim.0),
        shadow: Color32::from_black_alpha(if dark { 90 } else { 38 }),
        card: color(s.card),
        well: color(s.well),
        raised: color(s.raised),
    }
}

pub fn apply(ctx: &egui::Context, accent: usize) {
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light(), &colors(false, accent)));
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark(), &colors(true, accent)));
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    apply(ctx, WALLPAPER);
    ctx.all_styles_mut(|style| {
        for (text_style, size) in [
            (TextStyle::Heading, 20.0),
            (TextStyle::Body, 14.5),
            (TextStyle::Button, 14.5),
            (TextStyle::Small, 12.5),
        ] {
            style.text_styles.insert(text_style, FontId::proportional(size));
        }
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.menu_margin = Margin::same(6);
    });
}

fn visuals(mut v: Visuals, p: &Palette) -> Visuals {
    v.panel_fill = p.canvas;
    v.window_fill = p.surface;
    v.window_corner_radius = CornerRadius::same(22);
    v.menu_corner_radius = CornerRadius::same(16);
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    v.window_stroke = Stroke::new(1.0, p.line);
    v.extreme_bg_color = p.well;
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.ink);
    let w = &mut v.widgets;
    for (state, fill, stroke) in [
        (&mut w.noninteractive, p.surface, p.line),
        (&mut w.inactive, p.control, Color32::TRANSPARENT),
        (&mut w.hovered, p.control_hover, Color32::TRANSPARENT),
        (&mut w.active, p.control_hover, p.accent),
        (&mut w.open, p.control_hover, p.accent),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.5, p.ink);
        state.corner_radius = CornerRadius::same(12);
        state.expansion = 0.0;
    }
    v.widgets.hovered.expansion = 1.0;
    v.widgets.active.expansion = -0.5;
    v
}

/// Segoe UI pour l’interface, puis les polices de Windows pour les symboles, les émojis et les
/// écritures non latines.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let files = ["segoeui.ttf", "seguisym.ttf", "seguiemj.ttf", "malgun.ttf", "YuGothR.ttc", "Nirmala.ttc"];
    for (i, file) in files.into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(format!("{windows}\\Fonts\\{file}")) else {
            continue;
        };
        fonts.font_data.insert(file.into(), Arc::new(FontData::from_owned(bytes)));
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        if i == 0 {
            family.insert(0, file.into());
        } else {
            family.push(file.into());
        }
    }
    // Titres en demi-gras, comme dans Windows 11 ; à défaut, la police du texte.
    let mut title = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Ok(bytes) = std::fs::read(format!("{windows}\\Fonts\\seguisb.ttf")) {
        fonts.font_data.insert("seguisb.ttf".into(), Arc::new(FontData::from_owned(bytes)));
        title.insert(0, "seguisb.ttf".into());
    }
    fonts.families.insert(FontFamily::Name(TITLES.into()), title);
    ctx.set_fonts(fonts);
}

const TITLES: &str = "titres";

pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(TITLES.into()))
}

/// Une onde sonore blanche sur un carré arrondi.
pub fn icon() -> IconData {
    const SIZE: i32 = 64;
    const BARS: [i32; 5] = [10, 22, 34, 18, 8];
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let corner = |v: i32| (14 - v).max(v - (SIZE - 15)).max(0);
            let inside = corner(x).pow(2) + corner(y).pow(2) <= 14 * 14;
            let bar = BARS
                .iter()
                .enumerate()
                .any(|(i, half)| (x - (12 + 10 * i as i32)).abs() <= 2 && (y - 32).abs() <= half / 2 + 2);
            let color = match (inside, bar) {
                (false, _) => Color32::TRANSPARENT,
                (true, true) => Color32::WHITE,
                (true, false) => rgb(0x7A5AF0),
            };
            rgba.extend_from_slice(&color.to_array());
        }
    }
    IconData { rgba, width: SIZE as u32, height: SIZE as u32 }
}
