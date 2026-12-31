//! Le papier peint de Windows : une version très floue pour le fond, et sa couleur dominante.
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};
use smooth_shapes::color;
use std::path::PathBuf;
use std::sync::OnceLock;

static ACCENT: OnceLock<color::Color> = OnceLock::new();
const VIOLET: color::Color = color::rgb(0x8B7CFF);

/// Couleur tirée du papier peint, ou le violet de Smooth s'il est gris ou introuvable.
pub fn accent() -> color::Color {
    ACCENT.get().copied().unwrap_or(VIOLET)
}

pub struct Wallpaper(TextureHandle);

impl Wallpaper {
    pub fn load(ctx: &egui::Context) -> Self {
        let image = read().unwrap_or_else(painted);
        Self(ctx.load_texture("papier-peint", image, TextureOptions::LINEAR))
    }

    /// Couvre la fenêtre sans déformer l'image.
    pub fn paint(&self, ui: &Ui, rect: Rect) {
        let size = self.0.resolution_vec2();
        let scale = (rect.width() / size.x).max(rect.height() / size.y).max(0.001);
        let part = vec2(rect.width() / (size.x * scale), rect.height() / (size.y * scale));
        let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
        ui.painter().image(self.0.id(), rect, uv, Color32::WHITE);
    }
}

/// Copie du papier peint que Windows garde toujours au même endroit.
fn read() -> Option<ColorImage> {
    let file = PathBuf::from(std::env::var_os("APPDATA")?).join("Microsoft\\Windows\\Themes\\TranscodedWallpaper");
    let image = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let small = image.thumbnail(128, 128).into_rgba8();
    if let Some(found) = color::accent(&small) {
        let _ = ACCENT.set(found);
    }
    let soft = image::imageops::blur(&small, 7.);
    Some(ColorImage::from_rgba_unmultiplied([soft.width() as usize, soft.height() as usize], &soft))
}

/// Sans papier peint : les taches de couleur des images de Smooth.
fn painted() -> ColorImage {
    const SIZE: [usize; 2] = [96, 60];
    let spots = [
        (0.10, 0.10, [76., 58., 196.]),
        (0.45, 0.95, [28., 96., 208.]),
        (0.62, 0.35, [128., 48., 168.]),
        (0.90, 0.10, [196., 66., 124.]),
        (1.00, 0.55, [240., 138., 92.]),
        (0.30, 0.45, [18., 16., 44.]),
        (0.75, 0.95, [16., 16., 34.]),
    ];
    let mut pixels = Vec::with_capacity(SIZE[0] * SIZE[1]);
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let at = pos2(x as f32 / SIZE[0] as f32, y as f32 / SIZE[1] as f32);
            let (mut sum, mut total) = ([0f32; 3], 0f32);
            for (sx, sy, rgb) in spots {
                let weight = (-at.distance_sq(Pos2::new(sx, sy)) * 11.).exp() + 1e-4;
                total += weight;
                for (s, c) in sum.iter_mut().zip(rgb) {
                    *s += c * weight;
                }
            }
            let [r, g, b] = sum.map(|s| (s / total) as u8);
            pixels.push(Color32::from_rgb(r, g, b));
        }
    }
    ColorImage::new(SIZE, pixels)
}
