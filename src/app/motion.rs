//! Ressorts de Smooth (vendor/smooth-motion) et commandes qui s'en servent.
//!
//! Chaque valeur animée vit dans la mémoire d'egui. Un mouvement interrompu repart de sa position
//! et de sa vitesse du moment. Sans animations (`animation_time` nul), tout arrive aussitôt.
use super::glass::{Icon, icon};
use super::*;
use egui::{
    Align2, Context, CornerRadius, EventFilter, Id, Pos2, Rect, Response, Role, Sense, StrokeKind, WidgetInfo,
    accesskit, pos2,
};
use smooth_motion::{Animated, Motion, Spring};
use std::ops::RangeInclusive;
use std::sync::OnceLock;
use std::time::Instant;

pub fn tokens(ctx: &Context) -> Motion {
    Motion { reduced: ctx.global_style().animation_time <= 0., ..Default::default() }
}

fn now(ctx: &Context) -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now) + Duration::from_secs_f64(ctx.input(|i| i.time).max(0.))
}

/// Valeur à l'écran d'un ressort qui se dirige vers `target`, parti de `start` la première fois.
pub fn from(ctx: &Context, id: Id, start: f32, target: f32, spring: Option<Spring>) -> f32 {
    let now = now(ctx);
    let mut value = ctx.data(|d| d.get_temp::<Animated>(id)).unwrap_or_else(|| Animated::new(start));
    if value.target() != target || (spring.is_none() && !value.settled(now)) {
        value.go(now, target, spring);
    }
    ctx.data_mut(|d| d.insert_temp(id, value));
    if !value.settled(now) {
        ctx.request_repaint();
    }
    value.value(now)
}

pub fn spring(ctx: &Context, id: Id, target: f32, spring: Option<Spring>) -> f32 {
    from(ctx, id, target, target, spring)
}

/// Oublie un ressort : il repartira de son point de départ.
pub fn forget(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove::<Animated>(id));
}

/// 0 au repos, 1 enfoncé. Le relâchement rebondit et passe un peu sous zéro.
pub fn press(ctx: &Context, response: &Response) -> f32 {
    let (m, down) = (tokens(ctx), response.is_pointer_button_down_on());
    spring(ctx, response.id.with("press"), f32::from(down), if down { m.feedback() } else { m.bounce() })
}

/// 0 au repos, 1 sous le pointeur.
fn near(ctx: &Context, response: &Response) -> f32 {
    let target = f32::from(response.hovered() || response.has_focus());
    spring(ctx, response.id.with("near"), target, tokens(ctx).follow()).clamp(0., 1.)
}

/// Lumière qui part du point cliqué et reste dans le contour arrondi du bouton.
pub fn bloom(ui: &Ui, response: &Response, rect: Rect, radius: f32, color: Color32) {
    let ctx = ui.ctx();
    let id = response.id.with("bloom");
    let length = tokens(ctx).bloom().as_secs_f64();
    let time = ctx.input(|i| i.time);
    if response.clicked() && length > 0. {
        let at = response.interact_pointer_pos().unwrap_or(rect.center());
        ctx.data_mut(|d| d.insert_temp(id, (at - rect.min, time)));
    }
    let Some((offset, start)) = ctx.data(|d| d.get_temp::<(egui::Vec2, f64)>(id)) else { return };
    let t = if length > 0. { ((time - start) / length) as f32 } else { 1. };
    if t >= 1. {
        ctx.data_mut(|d| d.remove::<(egui::Vec2, f64)>(id));
        return;
    }
    ctx.request_repaint();

    const RINGS: u32 = 8;
    let at = (rect.min + offset).clamp(rect.min + vec2(1., 1.), rect.max - vec2(1., 1.));
    let front = (1. - (1. - t).powi(3)) * (rect.size().length() + 24.);
    let light = |distance: f32| color.gamma_multiply((1. - t) * ((front - distance) / 24.).clamp(0., 1.));
    let outline = outline(rect, radius);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(at, light(0.));
    for edge in &outline {
        for ring in 1..=RINGS {
            let point = at + (*edge - at) * (ring as f32 / RINGS as f32);
            mesh.colored_vertex(point, light(point.distance(at)));
        }
    }
    let spokes = outline.len() as u32;
    for spoke in 0..spokes {
        let (a, b) = (1 + spoke * RINGS, 1 + (spoke + 1) % spokes * RINGS);
        mesh.add_triangle(0, a, b);
        for ring in 0..RINGS - 1 {
            mesh.add_triangle(a + ring, a + ring + 1, b + ring + 1);
            mesh.add_triangle(a + ring, b + ring + 1, b + ring);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    use std::f32::consts::FRAC_PI_2;
    let radius = radius.min(rect.width() / 2.).min(rect.height() / 2.);
    let inner = rect.shrink(radius);
    let corners = [inner.right_bottom(), inner.left_bottom(), inner.left_top(), inner.right_top()];
    (0..4)
        .flat_map(|corner| (0..=8).map(move |step| (corner, FRAC_PI_2 * (corner as f32 + step as f32 / 8.))))
        .map(|(corner, angle)| corners[corner] + vec2(angle.cos(), angle.sin()) * radius)
        .collect()
}

/// Couleur du texte adaptée de part et d'autre du bord rempli, même au milieu d'une lettre.
fn two_tone(ui: &Ui, p: &Palette, edge: f32, at: Pos2, align: Align2, text: &str, size: f32) {
    let painter = ui.painter();
    let clip = painter.clip_rect();
    let edge = edge.clamp(clip.left(), clip.right());
    for (range, color) in [(clip.left()..=edge, p.on_accent), (edge..=clip.right(), p.ink)] {
        let area = Rect::from_x_y_ranges(range, clip.y_range());
        painter.with_clip_rect(area).text(at, align, text, FontId::proportional(size), color);
    }
}

fn focus_ring(ui: &Ui, p: &Palette, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.), radius + 2., (1.5, p.accent), StrokeKind::Outside);
    }
}

pub struct Level<'a> {
    pub icon: Icon,
    pub label: &'a str,
    /// Faux si le nom ne tient pas : il reste donné aux lecteurs d'écran.
    pub named: bool,
    pub range: RangeInclusive<f32>,
    pub step: f32,
    /// Valeur rétablie par un double-clic.
    pub reset: f32,
    pub show: fn(f32) -> String,
}

/// Curseur de Smooth : une capsule épaisse qui se remplit, l'icône dans la partie pleine.
pub fn level(ui: &mut Ui, p: &Palette, value: &mut f32, options: Level<'_>) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::click_and_drag());
    let (low, high) = (*options.range.start(), *options.range.end());
    let snap = |v: f32| ((v / options.step).round() * options.step).clamp(low, high);
    let (radius, before) = (rect.height() / 2., *value);
    if response.double_clicked() {
        *value = options.reset;
    } else if (response.is_pointer_button_down_on() || response.drag_stopped())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let part = (pos.x - rect.left() - radius) / (rect.width() - 2. * radius);
        *value = snap(low + (high - low) * part.clamp(0., 1.));
    }
    if response.has_focus() {
        let filter = EventFilter { horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
        let steps = ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
        if steps != 0. {
            *value = snap(*value + steps * options.step);
        }
    }
    let asked = |action| ui.input(|i| i.num_accesskit_action_requests(response.id, action)) as f32;
    let steps = asked(accesskit::Action::Increment) - asked(accesskit::Action::Decrement);
    if steps != 0. {
        *value = snap(*value + steps * options.step);
    }
    if *value != before {
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), options.label));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_min_numeric_value(f64::from(low));
        node.set_max_numeric_value(f64::from(high));
        node.set_numeric_value_step(f64::from(options.step));
        node.add_action(accesskit::Action::Increment);
        node.add_action(accesskit::Action::Decrement);
    });

    let part = (*value - low) / (high - low);
    let part = spring(ui.ctx(), response.id.with("fill"), part, tokens(ui.ctx()).feedback()).clamp(0., 1.);
    let glow = near(ui.ctx(), &response);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, p.control);
    painter.rect_filled(rect, radius, p.control_hover.gamma_multiply(0.4 * glow));
    let end = rect.left() + 2. * radius + (rect.width() - 2. * radius) * part;
    painter.rect_filled(Rect::from_min_max(rect.min, pos2(end, rect.bottom())), radius, p.accent);
    icon(painter, options.icon, rect.left_center() + vec2(18., 0.), p.on_accent);
    if options.named {
        let at = rect.left_center() + vec2(38., 0.);
        two_tone(ui, p, end, at, Align2::LEFT_CENTER, options.label, 14.);
    }
    let at = rect.right_center() - vec2(14., 0.);
    two_tone(ui, p, end, at, Align2::RIGHT_CENTER, &(options.show)(*value), 13.);
    focus_ring(ui, p, &response, rect, radius);
    response
}

/// Onglets de Smooth : un creux, et une plaque claire qui glisse sous le choix.
pub fn segments(ui: &mut Ui, p: &Palette, salt: &str, chosen: &mut usize, labels: &[&str]) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.), Sense::hover());
    let before = *chosen;
    let word = |label: &&str| ui.painter().layout_no_wrap((*label).to_owned(), theme::title(13.5), p.ink).size().x;
    let words: Vec<f32> = labels.iter().map(word).collect();
    let margin = (rect.width() - words.iter().sum::<f32>()) / labels.len() as f32;
    let cell = |i: usize| {
        let left = rect.left() + words[..i].iter().sum::<f32>() + i as f32 * margin;
        Rect::from_min_size(pos2(left, rect.top()), vec2(words[i] + margin, rect.height()))
    };
    let id = ui.scope_id().with(salt);
    let cells: Vec<_> = (0..labels.len()).map(|i| ui.interact(cell(i), id.with(i), Sense::click())).collect();
    if let Some(i) = cells.iter().position(Response::clicked) {
        *chosen = i;
    }
    ui.painter().rect_filled(rect, 12., p.well);
    let (target, follow) = (cell(*chosen), tokens(ui.ctx()).follow());
    let side = |name: &str, x: f32| {
        rect.left() + rect.width() * spring(ui.ctx(), id.with(name), (x - rect.left()) / rect.width(), follow)
    };
    let (left, right) = (side("left", target.left()), side("right", target.right()));
    let thumb = Rect::from_x_y_ranges(left..=right, rect.y_range()).intersect(rect).shrink(3.);
    ui.painter().rect_filled(thumb, 9., p.raised);
    for (i, (response, label)) in cells.iter().zip(labels).enumerate() {
        let current = i == *chosen;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, current, label));
        let color = if current { p.ink } else { p.muted.lerp_to_gamma(p.ink, near(ui.ctx(), response)) };
        ui.painter().text(cell(i).center(), Align2::CENTER_CENTER, label, theme::title(13.5), color);
        focus_ring(ui, p, response, cell(i).shrink(3.), 9.);
    }
    *chosen != before
}

/// Interrupteur sur toute la largeur, nom à gauche.
pub fn switch(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, label));
    let x = spring(ui.ctx(), response.id.with("knob"), f32::from(*on), tokens(ui.ctx()).follow());
    let down = press(ui.ctx(), &response);
    let track = Rect::from_center_size(rect.right_center() - vec2(20., 0.), vec2(40., 22.));
    let painter = ui.painter();
    painter.rect_filled(track, 11., p.control_hover.lerp_to_gamma(p.accent, x.clamp(0., 1.)));
    let knob = vec2(16. + 4. * down.max(0.), 16.);
    let room = track.width() - 6. - knob.x;
    let center = pos2(track.left() + 3. + knob.x / 2. + room * x, track.center().y);
    let color = p.ink.lerp_to_gamma(p.on_accent, x.clamp(0., 1.));
    painter.rect_filled(Rect::from_center_size(center, knob), 8., color);
    painter.text(rect.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(14.5), p.ink);
    focus_ring(ui, p, &response, track, 11.);
    response
}

/// Tuile des réglages rapides : icône ronde, nom et valeur. Un clic ouvre la liste des choix.
pub fn tile(ui: &mut Ui, p: &Palette, kind: Icon, label: &str, value: &mut usize, choices: &[&str], active: bool) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
    let current = choices.get(*value).copied().unwrap_or_default();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{label} : {current}")));
    let (glow, down) = (near(ui.ctx(), &response), press(ui.ctx(), &response));
    let body = rect.expand(0.8 * glow - 2.5 * down);
    let radius = 16.;
    let painter = ui.painter();
    painter.rect_filled(body, radius, if active { p.accent.gamma_multiply(0.3) } else { p.card });
    painter.rect_filled(body, radius, p.control.gamma_multiply(0.6 * glow));
    let circle = body.left_center() + vec2(26., 0.);
    painter.circle_filled(circle, 16., if active { p.accent } else { p.control });
    icon(painter, kind, circle, if active { p.on_accent } else { p.ink });
    let text = Rect::from_min_max(pos2(circle.x + 23., body.top()), body.max - vec2(8., 0.));
    let words = painter.with_clip_rect(text.intersect(painter.clip_rect()));
    words.text(pos2(text.left(), body.center().y - 1.), Align2::LEFT_BOTTOM, label, theme::title(13.5), p.ink);
    words.text(pos2(text.left(), body.center().y + 1.), Align2::LEFT_TOP, current, FontId::proportional(12.5), p.muted);
    bloom(ui, &response, body, radius, p.accent.gamma_multiply(0.4));
    focus_ring(ui, p, &response, body, radius);
    egui::Popup::menu(&response).gap(6.).width(rect.width().max(170.)).show(|ui| {
        ScrollArea::vertical().max_height(300.).show(ui, |ui| {
            for (i, choice) in choices.iter().enumerate() {
                let button = Button::selectable(i == *value, *choice).corner_radius(CornerRadius::same(10));
                if ui.add(button).clicked() {
                    *value = i;
                    ui.close();
                }
            }
        });
    });
    response.on_hover_text(format!("{label} : {current}"));
}
