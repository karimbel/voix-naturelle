//! Fond, panneaux de verre et boutons, dans le style de Smooth.
use super::*;
use crate::wallpaper::Wallpaper;
use egui::{Rect, Shape, Stroke, StrokeKind, pos2};

pub(super) struct Backdrop {
    wallpaper: Wallpaper,
    title_bar: Option<(bool, Color32)>,
}

impl Backdrop {
    pub fn new(ctx: &egui::Context) -> Self {
        Self { wallpaper: Wallpaper::load(ctx), title_bar: None }
    }

    /// Accorde la barre de titre de Windows au verre.
    pub fn update(&mut self, frame: &eframe::Frame, p: &Palette, dark: bool) {
        if self.title_bar != Some((dark, p.canvas)) {
            tint_title_bar(frame, dark, p.canvas);
            self.title_bar = Some((dark, p.canvas));
        }
    }

    pub fn paint(&self, ui: &Ui, p: &Palette, glass: bool) {
        let rect = ui.max_rect();
        if glass {
            self.wallpaper.paint(ui, rect);
        } else {
            ui.painter().rect_filled(rect, 0, p.canvas);
        }
    }
}

#[cfg(windows)]
fn tint_title_bar(frame: &eframe::Frame, dark: bool, color: Color32) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::*;
    let Ok(handle) = frame.window_handle() else { return };
    let RawWindowHandle::Win32(win) = handle.as_raw() else { return };
    let set = |key: i32, value: u32| {
        // Le HWND est emprunté à la fenêtre courante. Ces attributs DWM lisent un entier 32 bits.
        unsafe {
            DwmSetWindowAttribute(
                win.hwnd.get() as _,
                key as u32,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of_val(&value) as u32,
            );
        }
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
    set(DWMWA_CAPTION_COLOR, u32::from_le_bytes([color.r(), color.g(), color.b(), 0]));
}

#[cfg(not(windows))]
fn tint_title_bar(_: &eframe::Frame, _: bool, _: Color32) {}

/// Un îlot de verre. `pill` arrondit complètement les côtés, comme la barre de Smooth.
pub fn card(p: &Palette, glass: bool, pill: bool) -> Frame {
    Frame::new()
        .fill(if glass { p.glass } else { p.surface })
        .stroke((1., if glass { p.rim } else { p.line }))
        .shadow(egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: p.shadow })
        .corner_radius(if pill { 32 } else { 22 })
}

#[derive(Clone, Copy)]
pub enum Icon {
    Previous,
    Next,
    Play,
    Pause,
    Stop,
    Sound,
    Muted,
    Focus,
    Library,
    Folder,
    Export,
    Settings,
    Close,
    Globe,
    Story,
    Wave,
    Rain,
    Speed,
}

pub fn icon(painter: &egui::Painter, kind: Icon, c: egui::Pos2, color: Color32) {
    use Icon::*;
    let stroke = Stroke::new(1.6, color);
    let at = |x, y| c + vec2(x, y);
    let line = |x, y, u, v| {
        painter.line_segment([at(x, y), at(u, v)], stroke);
    };
    let triangle = |x: f32, sign: f32, h: f32| {
        let points = vec![at(x, h), at(x, -h), at(x + sign * h * 1.6, 0.)];
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    };
    let bar = |x, y, w, h, r| {
        painter.rect_filled(Rect::from_center_size(at(x, y), vec2(w, h)), r, color);
    };
    let arc = |x: f32, y: f32, radius: f32, from: f32, to: f32| {
        let point = |i| {
            let angle = from + (to - from) * i as f32 / 16.;
            at(x + radius * angle.cos(), y + radius * angle.sin())
        };
        painter.add(Shape::line((0..=16).map(point).collect(), stroke));
    };
    match kind {
        Previous | Next => {
            let s = if matches!(kind, Next) { 1. } else { -1. };
            triangle(-6. * s, s, 6.6);
            bar(s * 6., 0., 2.5, 13., 1.);
        }
        Play => triangle(-5.5, 1., 9.),
        Pause => {
            bar(-4., 0., 4.6, 17., 1.5);
            bar(4., 0., 4.6, 17., 1.5);
        }
        Stop => bar(0., 0., 12., 12., 3.),
        Sound | Muted => {
            painter.add(Shape::convex_polygon(
                vec![at(-8., -3.), at(-5., -3.), at(0., -7.), at(0., 7.), at(-5., 3.), at(-8., 3.)],
                color,
                Stroke::NONE,
            ));
            if matches!(kind, Muted) {
                line(4., -2., 8., 2.);
                line(4., 2., 8., -2.);
            } else {
                arc(0., 0., 4.5, -0.75, 0.75);
                arc(0., 0., 8., -0.75, 0.75);
            }
        }
        Export => {
            line(0., -7., 0., 3.);
            line(-4., -1., 0., 3.);
            line(0., 3., 4., -1.);
            line(-6., 7., 6., 7.);
        }
        Close => {
            line(-4.5, -4.5, 4.5, 4.5);
            line(-4.5, 4.5, 4.5, -4.5);
        }
        Folder => {
            let points = vec![at(-8., -6.), at(-2., -6.), at(0., -3.), at(8., -3.), at(8., 6.), at(-8., 6.)];
            painter.add(Shape::closed_line(points, stroke));
        }
        Library => {
            for x in [-7., -3., 1.] {
                line(x, -6., x, 6.);
            }
            line(4., -6., 7., 6.);
        }
        Focus => {
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    line(x * 7., y * 3., x * 7., y * 7.);
                    line(x * 7., y * 7., x * 3., y * 7.);
                }
            }
        }
        Settings => {
            for (y, x) in [(-5., 3.), (0., -3.), (5., 2.)] {
                line(-8., y, x - 2., y);
                line(x + 2., y, 8., y);
                painter.circle_stroke(at(x, y), 1.85, stroke);
            }
        }
        Globe => {
            painter.circle_stroke(c, 7., stroke);
            line(-7., 0., 7., 0.);
            painter.add(Shape::ellipse_stroke(c, vec2(3.2, 7.), stroke));
        }
        Story => {
            for (y, w) in [(-5., 7.), (0., 7.), (5., 2.)] {
                line(-7., y, w, y);
            }
        }
        Wave => {
            for (x, h) in [(-7., 5.), (-3.5, 11.), (0., 15.), (3.5, 9.), (7., 5.)] {
                bar(x, 0., 1.8, h, 1.);
            }
        }
        Rain => {
            use std::f32::consts::PI;
            arc(-3., -1., 3.6, PI * 0.5, PI * 1.45);
            arc(1., -2.5, 4.6, PI * 1.12, PI * 1.95);
            arc(4.6, -0.2, 2.8, PI * 1.6, PI * 2.5);
            line(-3., 2.6, 4.6, 2.6);
            for x in [-3., 1., 5.] {
                line(x, 5., x - 1., 8.);
            }
        }
        Speed => {
            use std::f32::consts::PI;
            arc(0., 1.5, 7.5, PI * 0.9, PI * 2.1);
            line(0., 1.5, 3.5, -2.5);
            painter.circle_filled(at(0., 1.5), 1.6, color);
        }
    }
}

pub fn action(
    ui: &mut Ui,
    p: &Palette,
    kind: Icon,
    label: &str,
    caption: &str,
    active: bool,
    enabled: bool,
) -> egui::Response {
    let play = matches!(kind, Icon::Play | Icon::Pause);
    let accent = matches!(kind, Icon::Export);
    let height = if play { 44. } else { 36. };
    let title = ui.painter().layout_no_wrap(caption.to_owned(), theme::title(13.5), Color32::WHITE);
    let width = if caption.is_empty() { height } else { title.size().x + 48. };
    let response = ui.add_enabled(enabled, Button::new("").min_size(vec2(width, height)).frame(false));
    let r = response.rect;
    let hover = enabled && (response.hovered() || response.has_focus());
    // Le bouton se soulève sous le pointeur, cède à l'appui puis rebondit.
    let follow = motion::tokens(ui.ctx()).follow();
    let glow = motion::spring(ui.ctx(), response.id.with("glow"), f32::from(hover), follow);
    let body = r.expand(1.2 * glow - 3. * motion::press(ui.ctx(), &response));
    // Comme dans Smooth : lecture en plein contraste, action principale en couleur, le reste discret.
    let (fill, color) = if play {
        (p.ink, p.surface)
    } else if accent {
        (p.accent, p.on_accent)
    } else if active {
        (p.accent.gamma_multiply(0.3), p.ink)
    } else if caption.is_empty() {
        (Color32::TRANSPARENT, p.ink)
    } else {
        (p.card, p.ink)
    };
    let mut painter = ui.painter().clone();
    if !enabled {
        painter.set_opacity(0.4);
    }
    let radius = if caption.is_empty() { 32. } else { 12. };
    painter.rect_filled(body, radius, fill);
    let light = if play || accent { p.on_accent.gamma_multiply(0.12) } else { p.control };
    painter.rect_filled(body, radius, light.gamma_multiply(glow.clamp(0., 1.)));
    motion::bloom(ui, &response, body, radius, if accent { p.on_accent } else { p.accent }.gamma_multiply(0.45));
    if response.has_focus() {
        painter.rect_stroke(r.expand(2.), radius + 2., (1.5, p.accent), StrokeKind::Outside);
    }
    let center = if caption.is_empty() { r.center() } else { pos2(r.left() + 21., r.center().y) };
    icon(&painter, kind, center, color);
    if !caption.is_empty() {
        let at = pos2(r.left() + 36., r.center().y - title.size().y * 0.5);
        painter.galley_with_override_text_color(at, title, color);
    }
    named(response, label)
}
