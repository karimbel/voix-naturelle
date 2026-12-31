use crate::app::motion;
use crate::theme::Palette;
use eframe::egui::{self, Align2, FontId, Rect, Sense, TextureHandle, Ui, pos2, vec2};

pub const NAMES: [&str; 10] = ["Léa", "Inès", "Clara", "Jade", "Rose", "Hugo", "Noé", "Paul", "Louis", "Amir"];

pub const PROFILES: [&str; 10] = [
    "Douce et chaleureuse",
    "Vive et complice",
    "Claire et précise",
    "Curieuse et enjouée",
    "Rêveuse et poétique",
    "Dynamique et expressif",
    "Détendu et spontané",
    "Narrateur posé",
    "Calme et attentif",
    "Intense et théâtral",
];

pub const INTROS: [&str; 10] = [
    "Bonjour, moi c’est Léa. Installez-vous bien, je vais vous raconter une histoire.",
    "Moi, c’est Inès. Entre nous, j’ai un petit secret à vous confier.",
    "Bonjour, je suis Clara. Prenons un exemple pour y voir plus clair.",
    "Salut, c’est Jade ! Vous avez vu cette lumière au fond du jardin ?",
    "Je m’appelle Rose. Ce soir, la lune a posé son reflet sur le lac.",
    "Moi, c’est Hugo ! Prêts pour le départ ? Trois, deux, un, c’est parti !",
    "Salut, c’est Noé. On prend un café et on en parle ?",
    "Je suis Paul. Au lever du jour, le port s’éveille lentement.",
    "Bonjour, je m’appelle Louis. Prenons le temps d’écouter ce qui nous entoure.",
    "Je suis Amir. Cette nuit, une seule décision va tout changer.",
];

pub struct Avatars(TextureHandle);

impl Avatars {
    pub fn new(ctx: &egui::Context) -> Self {
        let sheet = image::load_from_memory(include_bytes!("../assets/avatars.png"))
            .expect("Planche des voix")
            .thumbnail(800, 320)
            .into_rgb8();
        let size = [sheet.width() as usize, sheet.height() as usize];
        let image = egui::ColorImage::from_rgb(size, &sheet);
        Self(ctx.load_texture("voix", image, egui::TextureOptions::LINEAR))
    }

    pub fn paint(&self, ui: &Ui, index: usize, rect: Rect) {
        let x = (index % 5) as f32 * 0.2;
        let y = (index / 5) as f32 * 0.5;
        let uv = Rect::from_min_max(pos2(x + 0.002, y + 0.005), pos2(x + 0.198, y + 0.495));
        egui::Image::new(&self.0).uv(uv).corner_radius((rect.width() / 2.0) as u8).paint_at(ui, rect);
    }

    pub fn animate(&self, ui: &Ui, p: &Palette, index: usize, rect: Rect, level: f32) {
        // Repères normalisés par portrait : deux pupilles et centre des lèvres.
        let (lx, ly, rx, ry, mx, my) = [
            (0.405, 0.455, 0.661, 0.403, 0.567, 0.62),
            (0.412, 0.404, 0.658, 0.447, 0.506, 0.612),
            (0.40, 0.43, 0.636, 0.37, 0.56, 0.594),
            (0.403, 0.44, 0.63, 0.465, 0.504, 0.638),
            (0.405, 0.45, 0.642, 0.408, 0.557, 0.621),
            (0.41, 0.429, 0.64, 0.396, 0.547, 0.581),
            (0.389, 0.37, 0.629, 0.382, 0.51, 0.546),
            (0.392, 0.39, 0.63, 0.362, 0.526, 0.581),
            (0.406, 0.38, 0.64, 0.402, 0.506, 0.60),
            (0.40, 0.375, 0.632, 0.396, 0.499, 0.578),
        ][index];
        let time = ui.input(|i| i.time) as f32;
        let size = rect.width();
        let point = |x, y| rect.min + vec2(x, y) * size;
        let painter = ui.painter();
        let pulse = (time * 5.).sin() * 0.5 + 0.5;
        painter.circle_stroke(
            rect.center(),
            size * 0.5 + 2. + pulse * 2.,
            (2. + level * 2., p.accent.gamma_multiply(0.35 + pulse * 0.45)),
        );
        let dark = egui::Color32::from_rgb(70, 30, 30);
        if level > 0.08 {
            painter.add(egui::Shape::ellipse_filled(point(mx, my), vec2(0.068, level * 0.045) * size, dark));
        }
        if time.rem_euclid(3.6) < 0.16 {
            // Les paupières reprennent la teinte de la peau juste sous les yeux.
            for (x, y) in [(lx, ly), (rx, ry)] {
                let pos = point(x, y);
                let u = (index % 5) as f32 * 0.2 + 0.002 + x * 0.196;
                let v = (index / 5) as f32 * 0.5 + 0.005 + (y + 0.062) * 0.49;
                egui::Image::new(&self.0)
                    .uv(Rect::from_center_size(pos2(u, v), vec2(0.018, 0.005)))
                    .corner_radius(3)
                    .paint_at(ui, Rect::from_center_size(pos, vec2(0.15, 0.088) * size));
                painter.line_segment([pos - vec2(size * 0.052, 0.), pos + vec2(size * 0.052, 0.)], (1., dark));
            }
        }
    }

    pub fn button(
        &self,
        ui: &mut Ui,
        p: &Palette,
        index: usize,
        code: &str,
        selected: bool,
        favorite: bool,
        motion: Option<f32>,
    ) -> bool {
        let name = NAMES[index];
        let width = ui.available_width();
        let size = (width - 8.0).clamp(34.0, 50.0);
        let (rect, response) = ui.allocate_exact_size(vec2(width, size + 27.0), Sense::click());
        let label = format!("{name} · {code}");
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, &label));
        let center = rect.center_top() + vec2(0.0, size * 0.5 + 4.0);
        // Comme les icônes de la barre de Smooth, les portraits grossissent à l'approche du pointeur.
        let near = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|_| ui.rect_contains_pointer(ui.clip_rect()))
            .map_or(0.0, |pos| (1.0 - (pos.distance(center) / (width * 1.5)).powi(2)).max(0.0));
        let grow = motion::spring(ui.ctx(), response.id.with("near"), near, motion::tokens(ui.ctx()).follow());
        let size = size + 6.0 * grow - 5.0 * motion::press(ui.ctx(), &response);
        let portrait = Rect::from_center_size(center, vec2(size, size));
        self.paint(ui, index, portrait);
        if let Some(level) = motion {
            self.animate(ui, p, index, portrait, level);
        }
        let painter = ui.painter();
        if selected || response.hovered() || response.has_focus() {
            painter.circle_stroke(center, size * 0.5 + 3.0, (2.0, if selected { p.accent } else { p.muted }));
        }
        if selected {
            let badge = center + vec2(0.35, 0.35) * size;
            painter.circle_filled(badge, 8.0, p.accent);
            painter.line_segment([badge + vec2(-3.5, 0.0), badge + vec2(-1.0, 2.5)], (1.7, p.on_accent));
            painter.line_segment([badge + vec2(-1.0, 2.5), badge + vec2(3.5, -2.5)], (1.7, p.on_accent));
        }
        if favorite {
            let star = center - vec2(0.34, 0.34) * size;
            painter.circle_filled(star, 8.0, p.surface);
            painter.text(
                star,
                Align2::CENTER_CENTER,
                "★",
                FontId::proportional(14.0),
                crate::theme::colors(ui.visuals().dark_mode, 5).accent,
            );
        }
        painter.text(
            rect.center_bottom(),
            Align2::CENTER_BOTTOM,
            name,
            FontId::proportional(13.5),
            if selected { p.accent } else { p.ink },
        );
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label} · {}", PROFILES[index]))
            .clicked()
    }
}
