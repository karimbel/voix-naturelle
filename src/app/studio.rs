use super::*;
use crate::{ambience, avatars::NAMES};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Snapshot {
    #[serde(default)]
    mode: Mode,
    #[serde(default)]
    effect: Effect,
    name: String,
    text: String,
    speaker: usize,
    lang: String,
    speed: f32,
    quality: i32,
    timed: bool,
    bed: usize,
    level: f32,
}

#[derive(Default)]
pub(super) enum PanelKind {
    #[default]
    Closed,
    Preferences,
    Projects,
    History,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Studio {
    pub glass: bool,
    pub reduced_motion: bool,
    pub favorites: [bool; 10],
    pub mode: Mode,
    pub effect: Effect,
    #[serde(rename = "teinte")]
    pub accent: usize,
    theme: usize,
    pub volume: f32,
    pub focus: bool,
    pub ambience: usize,
    pub level: f32,
    projects: Vec<Snapshot>,
    history: Vec<Snapshot>,
    #[serde(skip)]
    pub panel: PanelKind,
    #[serde(skip)]
    title: String,
    #[serde(skip)]
    pub toast: Option<Instant>,
    #[serde(skip)]
    pending: Option<Snapshot>,
}

impl Default for Studio {
    fn default() -> Self {
        Self {
            glass: true,
            reduced_motion: false,
            favorites: [false; 10],
            mode: Mode::default(),
            effect: Effect::default(),
            accent: theme::WALLPAPER,
            theme: 0,
            volume: 1.,
            focus: false,
            ambience: 0,
            level: 0.25,
            projects: Vec::new(),
            history: Vec::new(),
            title: String::new(),
            panel: PanelKind::Closed,
            toast: None,
            pending: None,
        }
    }
}

impl Studio {
    pub fn close(&mut self) {
        self.pending = None;
        self.panel = PanelKind::Closed;
    }

    pub fn load(value: Option<String>, ctx: &egui::Context) -> Self {
        let mut s: Studio = value.as_deref().and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default();
        s.accent = s.accent.min(theme::WALLPAPER);
        s.theme = s.theme.min(2);
        s.ambience = s.ambience.min(3);
        s.level = s.level.clamp(0., 1.);
        s.volume = s.volume.clamp(0., 1.);
        s.projects.retain(valid);
        s.history.retain(valid);
        if s.theme != 0 {
            s.set_theme(ctx);
        }
        theme::apply(ctx, s.accent);
        s
    }

    fn set_theme(&self, ctx: &egui::Context) {
        use egui::ThemePreference::*;
        ctx.set_theme([System, Light, Dark][self.theme]);
    }

    pub fn bed(&self, rate: u32) -> Bed {
        Bed::new(self.ambience, self.level, rate)
    }

    pub fn remember(&mut self, snapshot: Snapshot) {
        self.history.retain(|s| s != &snapshot);
        self.history.insert(0, snapshot);
        self.history.truncate(20);
    }
}

fn valid(s: &Snapshot) -> bool {
    s.speaker < 10
        && s.bed < 4
        && (0.0..=1.0).contains(&s.level)
        && (0.7..=1.6).contains(&s.speed)
        && lang_by_code(&s.lang).is_some()
        && QUALITIES.iter().any(|q| q.1 == s.quality)
}

impl App {
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            mode: self.studio.mode,
            effect: self.studio.effect,
            name: self.text.trim().chars().take(50).collect::<String>().replace(['\r', '\n'], " "),
            text: self.text.clone(),
            speaker: self.voice.speaker as usize,
            speed: self.voice.speed,
            lang: self.voice.lang.into(),
            quality: self.voice.steps,
            timed: self.follow_timecodes,
            bed: self.studio.ambience,
            level: self.studio.level,
        }
    }

    pub(super) fn restore(&mut self, s: Snapshot) {
        self.playback = None;
        self.notice = None;
        self.text = s.text;
        self.voice = Voice {
            speaker: s.speaker as i32,
            lang: lang_by_code(&s.lang).unwrap_or("fr"),
            steps: s.quality,
            speed: s.speed,
        };
        self.follow_timecodes = s.timed;
        self.studio.ambience = s.bed;
        self.studio.level = s.level;
        self.studio.mode = s.mode;
        self.studio.effect = s.effect;
    }

    pub(super) fn preview(&mut self) {
        let line = crate::avatars::INTROS[self.voice.speaker as usize];
        let lang = self.voice.lang;
        let kind = self.studio.ambience;
        self.voice.lang = "fr";
        self.studio.ambience = 0;
        self.play_from(line.into(), 0);
        if let Some(b) = &mut self.playback {
            b.snapshot = None;
        }
        self.voice.lang = lang;
        self.studio.ambience = kind;
    }

    pub(super) fn studio_window(&mut self, ctx: &egui::Context) {
        use PanelKind::*;
        let rise = egui::Id::unique("studio-rise");
        let title = match self.studio.panel {
            Closed => return motion::forget(ctx, rise),
            Preferences => "Préférences",
            Projects | History => "Bibliothèque",
        };
        let p = &theme::colors(ctx.global_style().visuals.dark_mode, self.studio.accent);
        let rise = motion::from(ctx, rise, 40., 0., motion::tokens(ctx).panel());
        let mut open = true;
        egui::Window::new(title)
            .title_bar(false)
            .frame(glass::card(p, false, false).inner_margin(Margin::symmetric(18, 16)))
            .default_width(430.)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0., rise))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).font(theme::title(20.)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if action(ui, p, Icon::Close, "Fermer", "", false, true).clicked() {
                            open = false;
                        }
                    });
                });
                if matches!(self.studio.panel, Preferences) {
                    if motion::segments(ui, p, "theme", &mut self.studio.theme, &["Système", "Clair", "Sombre"]) {
                        self.studio.set_theme(ctx);
                    }
                    ui.add_space(6.);
                    ui.label(RichText::new("Couleur").small().color(p.muted));
                    ui.columns(3, |cols| {
                        for (i, label) in theme::ACCENTS.iter().enumerate() {
                            let ui = &mut cols[i % 3];
                            let color = theme::colors(ui.visuals().dark_mode, i).accent;
                            if ui
                                .selectable_value(
                                    &mut self.studio.accent,
                                    i,
                                    RichText::new(format!("●  {label}")).color(color),
                                )
                                .changed()
                            {
                                theme::apply(ctx, i);
                            }
                        }
                    });
                    ui.add_space(6.);
                    motion::switch(ui, p, &mut self.studio.glass, "Effets de transparence")
                        .on_hover_text("Papier peint flou derrière les panneaux. Sinon, un fond uni.");
                    motion::switch(ui, p, &mut self.studio.reduced_motion, "Réduire les animations")
                        .on_hover_text("Désactive les mouvements des portraits et les transitions. La progression audio reste visible.");
                    motion::switch(ui, p, &mut self.studio.focus, "Mode concentration");
                    return;
                }
                let mut tab = usize::from(matches!(self.studio.panel, History));
                if motion::segments(ui, p, "tab", &mut tab, &["Projets", "Historique"]) {
                    self.studio.panel = if tab == 0 { Projects } else { History };
                }
                let history = matches!(self.studio.panel, History);
                if history {
                    ui.label(
                        "Les 20 dernières générations sont recréées localement depuis leur script et leurs réglages.",
                    );
                } else {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.studio.title).hint_text("Nom du projet").desired_width(230.),
                        );
                        if ui
                            .add_enabled(!self.studio.title.trim().is_empty(), Button::new("Enregistrer une copie"))
                            .clicked()
                        {
                            let mut s = self.snapshot();
                            s.name = self.studio.title.trim().into();
                            self.studio.projects.insert(0, s);
                            self.studio.title.clear();
                        }
                    });
                }
                ui.separator();
                let list = if history { &self.studio.history } else { &self.studio.projects };
                if list.is_empty() {
                    ui.label(if history { "Aucune génération." } else { "Aucun projet enregistré." });
                }
                let mut selected = None;
                ScrollArea::vertical().max_height(225.).show(ui, |ui| {
                    for (i, s) in list.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(38., 38.), egui::Sense::hover());
                            self.avatars.paint(ui, s.speaker, r);
                            ui.vertical(|ui| {
                                ui.set_width(245.);
                                ui.add(egui::Label::new(&s.name).truncate()).on_hover_text(&s.name);
                                ui.small(format!(
                                    "{}  ·  {}  ·  {}×  ·  {}",
                                    NAMES[s.speaker],
                                    s.lang,
                                    s.speed,
                                    ambience::NAMES[s.bed]
                                ));
                                if s.mode != Mode::Natural || s.effect != Effect::Dry {
                                    ui.small(format!("{} · {}", s.mode.label(), s.effect.label()));
                                }
                            });
                            if ui.button(if history { "Réécouter" } else { "Ouvrir" }).clicked() {
                                selected = Some(i);
                            }
                        });
                    }
                });
                if let Some(i) = selected {
                    let s = list[i].clone();
                    if history {
                        let current = self.snapshot();
                        self.restore(s);
                        self.play();
                        let playing = self.playback.take();
                        let notice = self.notice.take();
                        self.restore(current);
                        self.playback = playing;
                        self.notice = notice;
                        self.studio.panel = Closed;
                    } else {
                        self.studio.pending = Some(s);
                    }
                }
                if history && !self.studio.history.is_empty() && ui.button("Effacer l’historique").clicked() {
                    self.studio.history.clear();
                }
                if !history && self.studio.pending.is_some() {
                    ui.label("Remplacer le script en cours par le projet sélectionné ?");
                    ui.horizontal(|ui| {
                        if ui.button("Remplacer").clicked() {
                            let s = self.studio.pending.take().unwrap();
                            self.restore(s);
                            self.studio.panel = Closed;
                        }
                        if ui.button("Annuler").clicked() {
                            self.studio.pending = None;
                        }
                    });
                }
            });
        if !open || matches!(self.studio.panel, Closed) {
            self.studio.close();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{capture, harness, wait};
    use egui_kittest::kittest::Queryable;

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn creative_settings() {
        let mut h = harness(egui::Theme::Dark);
        h.set_size(vec2(1080., 780.));
        h.step();
        h.get_by_label("Ajouter aux favoris").click();
        h.step();
        h.step();
        assert!(h.state().studio.favorites[0]);
        h.get_by_label("Hugo · M1").click();
        h.step();
        h.step();
        h.get_by_label("Ajouter aux favoris").click();
        h.step();
        h.step();
        let app = h.state_mut();
        app.studio.mode = Mode::Trailer;
        app.studio.effect = Effect::Cathedral;
        app.text = "[voix Hugo] Trois, deux, un… [pause 1 s] Les portes s’ouvrent.\n\n[voix Léa] Tu entends ? [respiration] La ville se réveille.".into();
        let saved = app.snapshot();
        let mut legacy = serde_json::to_value(&saved).unwrap();
        for field in ["effect", "mode"] {
            legacy.as_object_mut().unwrap().remove(field);
        }
        app.restore(serde_json::from_value(legacy).unwrap());
        assert_eq!((app.studio.mode, app.studio.effect), (Mode::Natural, Effect::Dry));
        app.restore(saved);
        assert_eq!((app.studio.mode, app.studio.effect), (Mode::Trailer, Effect::Cathedral));
        let copy: Studio = serde_json::from_str(&serde_json::to_string(&app.studio).unwrap()).unwrap();
        assert!(copy.favorites[0] && copy.favorites[5]);
        h.step();
        h.step();
        capture(&mut h, "creative.png");
        let path = std::env::temp_dir().join(format!("creative-{}.wav", std::process::id()));
        h.state_mut().export_to(path.clone());
        wait(&mut h, Duration::from_secs(30), |a| a.export.is_none());
        let wav = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(wav.len() > 44100 * 4);
        assert!(wav[wav.len() - 88200..].iter().any(|b| *b != 0));
    }

    #[test]
    #[ignore = "nécessite le modèle vocal, une carte graphique et une sortie audio"]
    fn dialogue_studio() {
        let mut h = harness(egui::Theme::Dark);
        h.set_size(vec2(1080., 780.));
        let script = "[voix Léa] Bonjour Hugo ! Tu entends la pluie ?\n\n[voix Hugo] Oui. [pause 1 s] On dirait que l’orage approche.\n\n[voix Jade] Rentrez vite, le café est prêt !";
        h.state_mut().text = script.into();
        h.state_mut().studio.ambience = 1;
        h.state_mut().studio.volume = 0.3;
        h.step();
        h.step();
        h.get_by_label("Écouter Léa").click();
        h.step();
        wait(&mut h, Duration::from_secs(12), |a| a.playback.as_ref().is_some_and(|b| b.done));
        assert_eq!(h.state().text, script);
        assert!(h.state().studio.history.is_empty());
        h.state_mut().play();
        wait(&mut h, Duration::from_secs(16), |a| a.playback.as_ref().is_some_and(|b| b.done));
        let b = h.state_mut().playback.as_mut().unwrap();
        b.player.pause();
        let target = b.received[0].1 + 0.2;
        b.seek_to(target);
        assert!((b.clock() - target).abs() < 0.05);
        assert!(b.player.is_paused());
        assert_eq!(h.state().active_voice(), 5);
        h.state().playback.as_ref().unwrap().player.play();
        h.step();
        h.step();
        capture(&mut h, "dialogue.png");
        h.state_mut().playback = None;
        let s = h.state_mut().snapshot();
        h.state_mut().studio.projects.push(s);
        let saved = serde_json::to_string(&h.state().studio).unwrap();
        let restored: Studio = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.history.len(), 1);
        assert_eq!(restored.projects[0].text, script);
        h.state_mut().studio.panel = PanelKind::Projects;
        for _ in 0..10 {
            h.step();
        }
        capture(&mut h, "projects.png");
        h.state_mut().studio.panel = PanelKind::Preferences;
        for _ in 0..10 {
            h.step();
        }
        capture(&mut h, "preferences.png");
        h.get_by_label("●  Lavande").click();
        h.step();
        h.step();
        assert_eq!(h.state().studio.accent, 1);
    }
}
