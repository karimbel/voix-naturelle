//! Interface de l'application.

mod badges;
mod glass;
use glass::{Icon, action};
pub mod motion;
mod studio;
mod timeline;
use crate::ambience::Bed;
use crate::directions::{self, Direction};
use crate::engine::{Engine, Event, Passage, Request, Voice, WavWriter};
use crate::sound::{Effect, Mode};
use crate::text::{self, Segment};
use crate::theme::{self, Palette};
use crate::timecode;
use eframe::egui::{
    self, Align, Button, CentralPanel, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Panel,
    ProgressBar, RichText, ScrollArea, TextBuffer, TextEdit, Ui,
    text::{CCursor, LayoutJob, TextFormat},
    vec2,
};
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::num::NonZero;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use studio::{Snapshot, Studio};

pub const TITLE: &str = "Voix naturelle";
pub const DEFAULT_STEPS: i32 = 8;

const NOTHING_TO_READ: &str = "Ce texte ne contient aucun mot à lire.";

const SAMPLE_TEXT: &str = "Bonjour ! Collez ici un article, un courriel ou le chapitre d'un livre, puis appuyez sur Lire.\n\nLa voix est calculée sur votre ordinateur : rien n'est envoyé sur Internet.";

const VOICES: [&str; 10] = ["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"];

const QUALITIES: [(&str, i32); 3] = [("Rapide", 5), ("Équilibrée", DEFAULT_STEPS), ("Fine", 16)];

const LANGUAGES: [(&str, &str); 31] = [
    ("fr", "Français"),
    ("en", "Anglais"),
    ("de", "Allemand"),
    ("ar", "Arabe"),
    ("bg", "Bulgare"),
    ("ko", "Coréen"),
    ("hr", "Croate"),
    ("da", "Danois"),
    ("es", "Espagnol"),
    ("et", "Estonien"),
    ("fi", "Finnois"),
    ("el", "Grec"),
    ("hi", "Hindi"),
    ("hu", "Hongrois"),
    ("id", "Indonésien"),
    ("it", "Italien"),
    ("ja", "Japonais"),
    ("lv", "Letton"),
    ("lt", "Lituanien"),
    ("nl", "Néerlandais"),
    ("pl", "Polonais"),
    ("pt", "Portugais"),
    ("ro", "Roumain"),
    ("ru", "Russe"),
    ("sk", "Slovaque"),
    ("sl", "Slovène"),
    ("sv", "Suédois"),
    ("cs", "Tchèque"),
    ("tr", "Turc"),
    ("uk", "Ukrainien"),
    ("vi", "Vietnamien"),
];

pub fn voice_by_name(name: &str) -> Option<i32> {
    VOICES.iter().position(|v| v.eq_ignore_ascii_case(name)).map(|i| i as i32)
}

pub fn lang_by_code(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().map(|&(c, _)| c).find(|c| *c == code)
}

enum EngineState {
    Loading,
    Ready { sample_rate: NonZero<u32> },
    Failed,
}

/// Lecture en cours. L'abandonner coupe le son et arrête la synthèse.
struct Playback {
    speaker: i32,
    estimate: f64,
    id: u64,
    text: Arc<str>,
    segments: Vec<Segment>,
    /// Premier passage demandé au moteur.
    first: usize,
    /// Position de départ sur la ligne de temps, en secondes.
    origin: f64,
    /// Silence initial et durée totale de chaque passage reçu, en secondes.
    received: Vec<(f64, f64)>,
    track: timeline::Track,
    snapshot: Option<Snapshot>,
    too_long: usize,
    done: bool,
    cancel: Arc<AtomicBool>,
    player: Player,
    _sink: MixerDeviceSink,
}

impl Playback {
    fn played(&self) -> usize {
        self.received.len() - self.player.len().min(self.received.len())
    }

    fn current(&self) -> usize {
        (self.first + self.played()).min(self.segments.len() - 1)
    }

    /// Position dans le passage en cours, en secondes.
    fn position(&self) -> f64 {
        if self.player.empty() { 0.0 } else { self.player.get_pos().as_secs_f64() + self.track.offset(self.played()) }
    }

    fn timed(&self) -> bool {
        self.segments.iter().any(|s| s.start.is_some())
    }

    fn clock(&self) -> f64 {
        let before: f64 = self.received[..self.played()].iter().map(|(_, total)| total).sum();
        self.origin + before + self.position()
    }

    /// En attente du prochain timecode.
    fn silent(&self) -> bool {
        self.timed() && self.received.get(self.played()).is_some_and(|(silence, _)| self.position() < *silence)
    }

    /// Passages où la lecture peut reprendre : tous, ou seulement ceux qui ont un timecode.
    fn previous(&self) -> Option<usize> {
        let start = self.restart_point(self.current());
        (0..start).rev().find(|&i| self.restart_point(i) == i)
    }

    fn next(&self) -> Option<usize> {
        (self.current() + 1..self.segments.len()).find(|&i| self.restart_point(i) == i)
    }

    fn restart_point(&self, index: usize) -> usize {
        if self.timed() { self.segments[..=index].iter().rposition(|s| s.start.is_some()).unwrap_or(0) } else { index }
    }

    fn finished(&self) -> bool {
        self.done && self.player.empty()
    }

    fn reading(&self) -> Range<usize> {
        self.segments[self.current()].range.clone()
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Export {
    snapshot: Snapshot,
    id: u64,
    wav: WavWriter,
    received: usize,
    too_long: usize,
    total: usize,
    cancel: Arc<AtomicBool>,
}

/// Silence puis parole, sans garder le silence en mémoire.
struct PassageSource {
    passage: Arc<Passage>,
    start: usize,
    bed: Bed,
    position: usize,
    sample_rate: NonZero<u32>,
}

impl Iterator for PassageSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let sample = match self.position.checked_sub(self.passage.before) {
            Some(i) => *self.passage.samples.get(i)?,
            None => self.passage.echo.get(self.position).copied().unwrap_or_default(),
        };
        self.position += 1;
        Some(self.bed.mix(self.start + self.position - 1, sample))
    }
}

impl Source for PassageSource {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.passage.before + self.passage.samples.len() - self.position)
    }

    fn channels(&self) -> NonZero<u16> {
        NonZero::<u16>::MIN
    }

    fn sample_rate(&self) -> NonZero<u32> {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let samples = self.passage.before + self.passage.samples.len();
        Some(Duration::from_secs_f64(samples as f64 / f64::from(self.sample_rate.get())))
    }
}

/// Timecodes trouvés dans le texte affiché, relus seulement quand il change.
#[derive(Default)]
struct Cues {
    estimate: f64,
    key: (f32, bool, Mode, Effect),
    text: String,
    found: bool,
}

impl Cues {
    fn update(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        let found = timecode::segments(text).iter().any(|s| s.start.is_some());
        *self = Self { text: text.to_owned(), found, ..Default::default() };
    }
}

enum Notice {
    Info(String),
    Error(String),
}

pub struct App {
    backdrop: glass::Backdrop,
    unmuted: f32,
    studio: Studio,
    avatars: crate::avatars::Avatars,
    engine: Engine,
    state: EngineState,
    text: String,
    voice: Voice,
    follow_timecodes: bool,
    cues: Cues,
    playback: Option<Playback>,
    export: Option<Export>,
    notice: Option<Notice>,
    next_id: u64,
    /// Dernier passage amené à l'écran pendant la lecture.
    scrolled_to: Option<(u64, usize)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<&Path>) -> Self {
        theme::install(&cc.egui_ctx);
        let stored = |key: &str| cc.storage.and_then(|s| s.get_string(key));
        let ctx = cc.egui_ctx.clone();
        let mut app = Self {
            backdrop: glass::Backdrop::new(&cc.egui_ctx),
            unmuted: 1.,
            studio: Studio::load(stored("studio"), &ctx),
            avatars: crate::avatars::Avatars::new(&cc.egui_ctx),
            engine: Engine::start(move || ctx.request_repaint()),
            state: EngineState::Loading,
            text: stored("text").unwrap_or_else(|| SAMPLE_TEXT.into()),
            voice: Voice {
                speaker: stored("voice").and_then(|v| voice_by_name(&v)).unwrap_or(0),
                lang: stored("lang").and_then(|l| lang_by_code(&l)).unwrap_or("fr"),
                speed: stored("speed").and_then(|s| s.parse().ok()).map_or(1.0, |s: f32| s.clamp(0.7, 1.6)),
                steps: stored("steps")
                    .and_then(|s| s.parse().ok())
                    .filter(|s| QUALITIES.iter().any(|q| q.1 == *s))
                    .unwrap_or(DEFAULT_STEPS),
            },
            follow_timecodes: stored("timecodes").is_none_or(|t| t != "non"),
            cues: Cues::default(),
            playback: None,
            export: None,
            notice: None,
            next_id: 0,
            scrolled_to: None,
        };
        if let Some(path) = file {
            app.open(path);
        }
        app
    }

    fn ready(&self) -> bool {
        matches!(self.state, EngineState::Ready { .. })
    }

    fn error(&mut self, message: impl Into<String>) {
        self.notice = Some(Notice::Error(message.into()));
    }

    /// Passages à lire, sans leurs timecodes si l'utilisateur a choisi de ne pas les suivre.
    fn segments(&self, text: &str, first: usize) -> Vec<Segment> {
        let mut segments = timecode::segments(text);
        if !self.follow_timecodes {
            for segment in &mut segments {
                (segment.start, segment.end) = (None, None);
            }
        }
        if let Some(remaining) = segments.get_mut(first..) {
            self.studio.mode.pace(remaining, self.voice.speed);
        }
        segments
    }

    fn submit(&mut self, text: Arc<str>, segments: Vec<Segment>, origin: f64) -> (u64, Arc<AtomicBool>) {
        self.next_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let voice = Voice { speed: self.studio.mode.speed(self.voice.speed), ..self.voice };
        let request = Request {
            id: self.next_id,
            text,
            segments,
            voice,
            effect: self.studio.effect,
            origin,
            cancel: cancel.clone(),
        };
        self.engine.submit(request);
        (self.next_id, cancel)
    }

    fn play(&mut self) {
        self.play_from(self.text.as_str().into(), 0);
    }

    fn play_from(&mut self, text: Arc<str>, first: usize) {
        self.playback = None;
        let segments = self.segments(&text, first);
        if !self.ready() {
            return;
        }
        if first >= segments.len() {
            return self.error(NOTHING_TO_READ);
        }
        // Ouvert à chaque lecture : la sortie audio par défaut a pu changer entre-temps.
        let mut sink = match DeviceSinkBuilder::open_default_sink() {
            Ok(sink) => sink,
            Err(e) => return self.error(format!("Aucune sortie audio utilisable : {e}")),
        };
        sink.log_on_drop(false);
        self.notice = None;
        // Depuis le début, le silence avant le premier timecode est respecté ; ailleurs, on
        // démarre directement sur le passage demandé.
        let origin = match segments[first].start {
            Some(start) if first > 0 => start,
            _ => timecode::base(&segments),
        };
        let EngineState::Ready { sample_rate } = self.state else { return };
        let player = Player::connect_new(sink.mixer());
        player.set_volume(self.studio.volume);
        let (id, cancel) = self.submit(text.clone(), segments[first..].to_vec(), origin);
        self.playback = Some(Playback {
            speaker: self.voice.speaker,
            estimate: self.estimate_duration(&text, &segments[first..]),
            id,
            text,
            segments,
            first,
            origin,
            received: Vec::new(),
            track: timeline::Track::new(sample_rate, self.studio.bed(sample_rate.get())),
            snapshot: Some(self.snapshot()),
            too_long: 0,
            done: false,
            cancel,
            player,
            _sink: sink,
        });
    }

    /// Reprend la lecture à un autre passage, avec les réglages actuels.
    fn restart_at(&mut self, index: usize) {
        if let Some(playback) = self.playback.take() {
            let original = if *playback.text != self.text {
                let Some(settings) = playback.snapshot.clone() else { return };
                let current = self.snapshot();
                self.restore(settings);
                Some(current)
            } else {
                None
            };
            // Le suivi des timecodes a pu être activé entre-temps : on repart d'un timecode.
            let segments = self.segments(&playback.text, 0);
            let timed = segments[..=index].iter().rposition(|s| s.start.is_some());
            self.play_from(playback.text.clone(), timed.unwrap_or(index));
            if let Some(original) = original {
                let next = self.playback.take();
                let notice = self.notice.take();
                self.restore(original);
                self.playback = next;
                self.notice = notice;
            }
        }
    }

    fn toggle(&mut self) {
        match &self.playback {
            Some(playback) if playback.player.is_paused() => playback.player.play(),
            Some(playback) => playback.player.pause(),
            None => self.play(),
        }
    }

    fn open_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Texte", &["txt", "srt", "vtt", "md", "csv", "log"])
            .add_filter("Tous les fichiers", &["*"])
            .pick_file();
        if let Some(path) = file {
            self.open(&path);
        }
    }

    fn open(&mut self, path: &Path) {
        match std::fs::read(path) {
            Ok(bytes) if bytes.starts_with(b"%PDF") || bytes.starts_with(b"PK\x03\x04") => {
                self.error(
                    "Ce format n'est pas pris en charge : ouvrez un fichier texte, ou copiez-collez son contenu.",
                );
            }
            Ok(bytes) => {
                self.playback = None;
                self.notice = None;
                let text = text::decode(&bytes).replace("\r\n", "\n");
                self.text = timecode::simplify(&text).unwrap_or(text);
            }
            Err(e) => self.error(format!("Impossible d'ouvrir {} : {e}", path.display())),
        }
    }

    fn export_dialog(&mut self) {
        let Some(path) =
            rfd::FileDialog::new().add_filter("Audio WAV", &["wav"]).set_file_name("lecture.wav").save_file()
        else {
            return;
        };
        self.export_to(path);
    }

    fn export_to(&mut self, path: PathBuf) {
        let EngineState::Ready { sample_rate } = self.state else { return };
        let text: Arc<str> = self.text.as_str().into();
        let segments = self.segments(&text, 0);
        if segments.is_empty() {
            return self.error(NOTHING_TO_READ);
        }
        let mut wav = match WavWriter::create(path, sample_rate.get()) {
            Ok(wav) => wav,
            Err(e) => return self.error(format!("Impossible de créer le fichier : {e}")),
        };
        self.notice = None;
        let (total, origin) = (segments.len(), timecode::base(&segments));
        let (id, cancel) = self.submit(text, segments, origin);
        wav.bed = self.studio.bed(sample_rate.get());
        self.export = Some(Export { snapshot: self.snapshot(), id, wav, received: 0, too_long: 0, total, cancel });
    }

    fn handle_events(&mut self) {
        while let Ok(event) = self.engine.events.try_recv() {
            match event {
                Event::Ready { sample_rate } => match NonZero::new(sample_rate) {
                    Some(sample_rate) => self.state = EngineState::Ready { sample_rate },
                    None => self.state = EngineState::Failed,
                },
                Event::Failed(message) => {
                    self.state = EngineState::Failed;
                    self.error(message);
                }
                Event::Chunk { id, passage, mouth } => self.receive(id, passage, mouth),
                Event::Done { id } => {
                    if let Some(playback) = self.playback.as_mut().filter(|p| p.id == id) {
                        playback.done = true;
                        if let Some(snapshot) = playback.snapshot.clone() {
                            self.studio.remember(snapshot);
                        }
                    }
                    if let Some(export) = self.export.take_if(|e| e.id == id) {
                        self.save_export(export);
                    }
                }
                Event::Error { id, message } => {
                    let playing = self.playback.take_if(|p| p.id == id).is_some();
                    let exporting = self.export.take_if(|e| e.id == id).is_some();
                    if playing || exporting {
                        self.error(message);
                    }
                }
            }
        }
    }

    fn receive(&mut self, id: u64, passage: Passage, mouth: Vec<f32>) {
        let EngineState::Ready { sample_rate } = self.state else { return };
        if let Some(playback) = self.playback.as_mut().filter(|p| p.id == id) {
            let seconds = |samples: usize| samples as f64 / f64::from(sample_rate.get());
            playback.received.push((seconds(passage.before), seconds(passage.before + passage.samples.len())));
            playback.too_long += usize::from(passage.too_long);
            playback.track.push(&playback.player, passage, mouth);
        } else if let Some(export) = self.export.as_mut().filter(|e| e.id == id) {
            export.received += 1;
            export.too_long += usize::from(passage.too_long);
            if let Err(e) = export.wav.write(&passage) {
                export.cancel.store(true, Ordering::Relaxed);
                let message = format!("Impossible d'enregistrer {} : {e}", export.wav.path().display());
                self.export = None;
                self.error(message);
            }
        }
    }

    fn save_export(&mut self, export: Export) {
        let path = export.wav.path().display().to_string();
        let name = export.wav.path().file_name().unwrap_or_default().display().to_string();
        let folder = export.wav.path().parent().unwrap_or(Path::new("")).display().to_string();
        let result = export.wav.finish();
        if result.is_ok() {
            self.studio.remember(export.snapshot);
            self.studio.toast = Some(std::time::Instant::now());
        }
        self.notice = Some(match result {
            Ok(()) if export.too_long > 0 => {
                Notice::Error(format!("{} · Enregistré : {path}", too_long(export.too_long)))
            }
            Ok(()) => Notice::Info(format!("{name} enregistré dans {folder}")),
            Err(e) => Notice::Error(format!("Impossible d'enregistrer {path} : {e}")),
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let p = &theme::colors(ui.visuals().dark_mode, self.studio.accent);
            let (logo, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
            ui.painter().rect_filled(logo, 11, p.accent);
            for (i, height) in [6., 14., 22., 12., 6.].into_iter().enumerate() {
                let center = logo.center() + vec2(i as f32 * 4.5 - 9., 0.);
                ui.painter().rect_filled(egui::Rect::from_center_size(center, vec2(2.6, height)), 2, p.on_accent);
            }
            ui.label(RichText::new(TITLE).font(theme::title(18.)));
            if ui.available_width() > 730.0 {
                Frame::new().corner_radius(16).fill(p.accent.gamma_multiply(0.13)).inner_margin(Margin::symmetric(10,4))
                    .show(ui, |ui| { ui.label(RichText::new("●  En local").small().color(p.accent))
                        .on_hover_text("Le texte et la voix restent sur cet ordinateur."); });
            }
            let compact = ui.available_width() < 575.;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                if action(ui,p,Icon::Settings,"Préférences","",false,true).clicked() {
                    self.studio.panel = studio::PanelKind::Preferences;
                }
                let can_export = self.ready() && self.export.is_none() && has_words(&self.text);
                if action(ui,p,Icon::Export,"Exporter en WAV","Exporter en WAV",false,can_export).clicked() {
                    self.export_dialog();
                }
                if action(ui,p,Icon::Folder,"Ouvrir un texte",if compact {""} else {"Ouvrir"},false,true)
                    .on_hover_text("Ou déposez le fichier dans la fenêtre").clicked() { self.open_dialog(); }
                if action(ui,p,Icon::Library,"Bibliothèque","Bibliothèque",false,true).clicked() {
                    self.studio.panel = studio::PanelKind::Projects;
                }
                if action(ui,p,Icon::Focus,"Mode concentration",if compact {""} else {"Focus"},self.studio.focus,true)
                    .on_hover_text("Afficher ou masquer les réglages").clicked() {
                    self.studio.focus = !self.studio.focus;
                }
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui, p: &Palette) {
        let before = (self.voice, self.follow_timecodes, self.studio.mode, self.studio.effect);
        let mut dragging = false;

        let bed_before = (self.studio.ambience, self.studio.level);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let index = self.voice.speaker as usize;
                let (name, profile) = (crate::avatars::NAMES[index], crate::avatars::PROFILES[index]);
                let listen = ui.add_enabled(self.ready(), Button::new("▶  Écouter"));
                motion::bloom(ui, &listen, listen.rect, 12., p.accent.gamma_multiply(0.4));
                if named(listen, &format!("Écouter {name}"))
                    .on_hover_text("Préécoute en français · remplace la lecture en cours")
                    .clicked()
                {
                    self.preview();
                }
                let favorite = &mut self.studio.favorites[index];
                let (star, hint) = if *favorite { ("★", "Retirer des favoris") } else { ("☆", "Ajouter aux favoris") };
                let color = if *favorite { theme::colors(ui.visuals().dark_mode, 5).accent } else { p.muted };
                if named(ui.add(Button::new(RichText::new(star).color(color))), hint).clicked() {
                    *favorite = !*favorite;
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.label(RichText::new(name).font(theme::title(18.)));
                    ui.add(egui::Label::new(RichText::new(profile).small().color(p.muted)).truncate());
                });
            });
        });
        ui.spacing_mut().item_spacing = vec2(4., 6.);
        for (label, row) in [("Femmes", 0..5), ("Hommes", 5..10)] {
            ui.label(RichText::new(label).small().color(p.muted));
            ui.columns(5, |columns| {
                for (column, index) in columns.iter_mut().zip(row) {
                    let motion = self.motion().filter(|_| self.active_voice() == index);
                    if self.avatars.button(
                        column,
                        p,
                        index,
                        VOICES[index],
                        self.voice.speaker == index as i32,
                        self.studio.favorites[index],
                        motion,
                    ) {
                        self.voice.speaker = index as i32;
                    }
                }
            });
        }
        ui.add_space(4.);
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        let mut lang = LANGUAGES.iter().position(|l| l.0 == self.voice.lang).unwrap_or(0);
        let mut mode = Mode::ALL.iter().position(|m| *m == self.studio.mode).unwrap_or(0);
        let mut effect = Effect::ALL.iter().position(|e| *e == self.studio.effect).unwrap_or(0);
        ui.columns(2, |cols| {
            let on = lang != 0;
            motion::tile(&mut cols[0], p, Icon::Globe, "Langue", &mut lang, &LANGUAGES.map(|l| l.1), on);
            let on = self.studio.mode != Mode::Natural;
            motion::tile(&mut cols[1], p, Icon::Story, "Narration", &mut mode, &Mode::ALL.map(|m| m.label()), on);
        });
        ui.columns(2, |cols| {
            let on = self.studio.effect != Effect::Dry;
            motion::tile(&mut cols[0], p, Icon::Wave, "Effet vocal", &mut effect, &Effect::ALL.map(|e| e.label()), on);
            let on = self.studio.ambience != 0;
            motion::tile(&mut cols[1], p, Icon::Rain, "Ambiance", &mut self.studio.ambience, &crate::ambience::NAMES, on);
        });
        self.voice.lang = LANGUAGES[lang].0;
        self.studio.mode = Mode::ALL[mode];
        self.studio.effect = Effect::ALL[effect];
        let speed = motion::Level {
            icon: Icon::Speed,
            label: "Vitesse",
            named: true,
            range: 0.7..=1.6,
            step: 0.05,
            reset: 1.,
            show: |v| format!("{v:.2}×").replace('.', ","),
        };
        dragging |= motion::level(ui, p, &mut self.voice.speed, speed)
            .on_hover_text("Double-clic : vitesse normale")
            .is_pointer_button_down_on();
        if self.studio.ambience != 0 {
            let level = motion::Level {
                icon: Icon::Rain,
                label: "Ambiance",
                named: true,
                range: 0.0..=1.0,
                step: 0.01,
                reset: 0.25,
                show: percent,
            };
            dragging |= motion::level(ui, p, &mut self.studio.level, level)
                .on_hover_text("Double-clic : 25 %")
                .is_pointer_button_down_on();
        }
        let mut quality = QUALITIES.iter().position(|q| q.1 == self.voice.steps).unwrap_or(1);
        if motion::segments(ui, p, "quality", &mut quality, &QUALITIES.map(|q| q.0)) {
            self.voice.steps = QUALITIES[quality].1;
        }
        if self.cues.found {
            motion::switch(ui, p, &mut self.follow_timecodes, "Suivre les timecodes");
        }
        ui.add_space(6.);
        ui.collapsing("Guide des timecodes", |ui| {
            ui.label("Écrivez 00:05 au début d’une ligne pour la lire à 5 secondes. Le menu Dialogue insère un changement de voix qui reste actif jusqu’au suivant.");
        });

        // Un réglage modifié pendant la lecture s'applique tout de suite au passage en cours.
        let pending = ui.scope_id().with("pending-restart");
        let changed = bed_before != (self.studio.ambience, self.studio.level)
            || (self.voice, self.follow_timecodes, self.studio.mode, self.studio.effect) != before
            || ui.data(|d| d.get_temp(pending).unwrap_or(false));
        ui.data_mut(|d| d.insert_temp(pending, changed && dragging));
        if changed
            && !dragging
            && let Some(playback) = &self.playback
        {
            if playback.snapshot.is_none() || *playback.text != self.text {
                self.playback = None;
                return;
            }
            let (index, paused) = (playback.current(), playback.player.is_paused());
            self.restart_at(index);
            if paused && let Some(playback) = &self.playback {
                playback.player.pause();
            }
        }
    }

    /// La barre du bas : trois îlots de verre, celui du lecteur au milieu.
    fn transport(&mut self, ui: &mut Ui, p: &Palette) {
        const HEIGHT: f32 = 64.;
        const GAP: f32 = 10.;
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), egui::Sense::hover());
        let side = (bar.width() * 0.22).clamp(150., 230.);
        let left = bar.with_max_x(bar.left() + side);
        let right = bar.with_min_x(bar.right() - side);
        let middle = egui::Rect::from_min_max(
            egui::pos2(left.right() + GAP, bar.top()),
            egui::pos2(right.left() - GAP, bar.bottom()),
        );
        for island in [left, middle, right] {
            ui.painter().add(glass::card(p, self.studio.glass, true).paint(island));
        }
        let inside = |island: egui::Rect| {
            egui::UiBuilder::new()
                .max_rect(island.shrink2(vec2(12., 8.)))
                .layout(Layout::left_to_right(Align::Center))
        };
        ui.scope_builder(inside(left), |ui| self.speaker_island(ui, p));
        ui.scope_builder(inside(middle), |ui| self.player_island(ui, p));
        ui.scope_builder(inside(right), |ui| self.volume_island(ui, p));
    }

    fn speaker_island(&mut self, ui: &mut Ui, p: &Palette) {
        let position = self.playback.as_ref().map(|b| (b.current(), b.segments.len(), b.player.is_paused()));
        let index = self.active_voice();
        let (rect, _) = ui.allocate_exact_size(vec2(42., 42.), egui::Sense::hover());
        self.avatars.paint(ui, index, rect);
        if let Some(level) = self.motion() {
            self.avatars.animate(ui, p, index, rect, level);
        }
        let area = ui.available_rect_before_wrap();
        let area = egui::Rect::from_center_size(area.center(), vec2(area.width(), 38.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.label(RichText::new(crate::avatars::NAMES[index]).font(theme::title(14.5)));
            ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
            if self.playback.as_ref().is_some_and(|b| b.snapshot.is_none()) {
                ui.label(RichText::new("Préécoute").color(p.muted));
            } else if self.export.is_none() && self.notice.is_none() {
                ui.horizontal(|ui| self.status(ui, p, position));
            }
        });
    }

    fn player_island(&mut self, ui: &mut Ui, p: &Palette) {
        ui.spacing_mut().item_spacing.x = 4.;
        let paused = self.playback.as_ref().map(|b| b.player.is_paused());
        let previous = self.playback.as_ref().and_then(Playback::previous);
        if action(ui, p, Icon::Previous, "Phrase précédente", "", false, previous.is_some()).clicked() {
            self.restart_at(previous.unwrap_or(0));
        }
        let (kind, label) = match paused {
            Some(false) => (Icon::Pause, "Pause"),
            Some(true) => (Icon::Play, "Reprendre"),
            None => (Icon::Play, "Lire"),
        };
        let enabled = paused.is_some() || (self.ready() && has_words(&self.text));
        if action(ui, p, kind, label, "", false, enabled).on_hover_text("Ctrl+Entrée").clicked() {
            self.toggle();
        }
        let next = self.playback.as_ref().and_then(Playback::next);
        if action(ui, p, Icon::Next, "Phrase suivante", "", false, next.is_some()).clicked() {
            self.restart_at(next.unwrap_or(0));
        }
        if action(ui, p, Icon::Stop, "Arrêter", "", false, paused.is_some()).on_hover_text("Échap").clicked() {
            self.playback = None;
        }
        ui.add_space(6.);
        self.timeline(ui, p);
    }

    fn volume_island(&mut self, ui: &mut Ui, p: &Palette) {
        let muted = self.studio.volume == 0.;
        let (kind, label) = if muted { (Icon::Muted, "Rétablir le son") } else { (Icon::Sound, "Couper le son") };
        let mut changed = false;
        if action(ui, p, kind, label, "", muted, true).clicked() {
            if muted {
                self.studio.volume = self.unmuted;
            } else {
                self.unmuted = self.studio.volume;
                self.studio.volume = 0.;
            }
            changed = true;
        }
        let volume = motion::Level {
            icon: Icon::Wave,
            label: "Volume d’écoute",
            named: false,
            range: 0.0..=1.0,
            step: 0.01,
            reset: 1.,
            show: percent,
        };
        changed |= motion::level(ui, p, &mut self.studio.volume, volume).on_hover_text("Volume d’écoute").changed();
        if changed && let Some(b) = &self.playback {
            b.player.set_volume(self.studio.volume);
        }
    }

    fn notifications(&mut self, ui: &Ui, p: &Palette) {
        let id = egui::Id::unique("export-notice");
        let visible = self.export.is_some() || self.notice.is_some();
        if !visible {return motion::forget(ui.ctx(), id);}
        let progress = self.export.is_some();
        let error = matches!(self.notice,Some(Notice::Error(_)));
        // La pilule s'ouvre depuis une petite capsule et change de largeur sans saut.
        let width = motion::from(ui.ctx(), id, 90., if progress {380.} else {340.}, motion::tokens(ui.ctx()).panel());
        egui::Area::new(id).order(egui::Order::Foreground).movable(false)
            .anchor(egui::Align2::CENTER_BOTTOM,vec2(0.,-98.))
            .show(ui.ctx(),|ui| {
                glass::card(p,false,true).inner_margin(Margin::symmetric(14,8)).corner_radius(24)
                    .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        if progress {return self.status(ui,p,None);}
                        ui.label(RichText::new(if error {"!"} else {"✓"}).size(18.).color(if error {p.error} else {p.accent}));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let close = action(ui,p,Icon::Close,"Fermer la notification","",false,true).clicked();
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.status(ui,p,None));
                            if close {self.notice = None;}
                        });
                    });
                });
            });
    }

    fn status(&mut self, ui: &mut Ui, p: &Palette, position: Option<(usize, usize, bool)>) {
        let mut cancel_export = false;
        if let Some(export) = &self.export {
            if ui.button("Annuler l'export").clicked() {
                cancel_export = true;
            }
            let label = format!("Export : {} sur {}", export.received, export.total);
            ui.add(
                ProgressBar::new(export.received as f32 / export.total as f32)
                    .fill(p.accent.gamma_multiply(0.45))
                    .text(label),
            );
        } else if let Some(notice) = &self.notice {
            let (message, color) = match notice {
                Notice::Info(message) => (message, p.ink),
                Notice::Error(message) => (message, p.error),
            };
            ui.add(egui::Label::new(RichText::new(message).color(color)).truncate()).on_hover_text(message);
        } else if let Some((index, total, _)) = position {
            let mut status = format!("Passage {} sur {total}", index + 1);
            if let Some(playback) = self.playback.as_ref().filter(|b| b.timed()) {
                status = format!("{} · {status}", timecode::format(playback.clock()));
                if playback.too_long > 0 {
                    status = format!("{status} · {}", too_long(playback.too_long));
                }
            }
            ui.add(egui::Label::new(RichText::new(&status).color(p.muted)).truncate()).on_hover_text(&status);
        } else if matches!(self.state, EngineState::Loading) {
            ui.spinner();
            ui.label(RichText::new("Chargement de la voix…").color(p.muted));
        } else {
            let count = self.text.chars().count();
            let plural = if count > 1 { "s" } else { "" };
            ui.label(RichText::new(format!("{count} caractère{plural}")).color(p.muted));
        }
        if cancel_export && let Some(export) = self.export.take() {
            export.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn editor(&mut self, ui: &mut Ui, p: &Palette) {
        let id = egui::Id::unique("script-editor");
        let selected = badges::prepare_delete(ui, id, &self.text);
        ui.horizontal(|ui| {
            let compact = ui.available_width() <= 420.;
            if let Some(range) = selected {
                if ui.button(RichText::new("×  Supprimer").color(p.error)).clicked() {
                    badges::remove(ui, id, &mut self.text, range);
                }
                if compact {
                    return;
                }
            } else if !compact {
                ui.label(RichText::new("Script").font(theme::title(18.)));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding.x = 8.;
                let mut insert = None;
                ui.menu_button("Dialogue", |ui| {
                    ui.menu_button("Indications de jeu", |ui| {
                        for label in ["appuyer", "ton complice", "normal"] {
                            if ui.button(format!("[{label}]")).clicked() {
                                insert = Some(format!("[{label}] "));
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    ui.label("Changer de voix au curseur");
                    let mut order = std::array::from_fn::<_, 10, _>(|i| i);
                    order.sort_by_key(|&i| !self.studio.favorites[i]);
                    for i in order {
                        let name = crate::avatars::NAMES[i];
                        let label = if self.studio.favorites[i] { format!("★  {name}") } else { name.to_owned() };
                        if ui.button(label).clicked() {
                            insert = Some(format!("[voix {name}] "));
                            ui.close();
                        }
                    }
                });
                for (label, tag) in [("＋ Respiration", "[respiration] "), ("＋ Pause", "[pause 1 s] ")] {
                    if ui.button(label).on_hover_text(format!("Insérer {tag}au curseur")).clicked() {
                        insert = Some(tag.to_owned());
                    }
                }
                if let Some(tag) = insert {
                    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    let count = self.text.chars().count();
                    let at = state.cursor.char_range().map_or(count, |r| r.primary.index.0.min(count));
                    let needs_space = at > 0 && self.text.chars().nth(at - 1).is_some_and(|c| !c.is_whitespace());
                    let insertion = if needs_space { format!(" {tag}") } else { tag.to_owned() };
                    let end = at + self.text.insert_text(&insertion, egui::text::CharIndex(at));
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(CCursor::new(end))));
                    state.store(ui.ctx(), id);
                    ui.memory_mut(|m| m.request_focus(id));
                }
            });
        });
        ui.separator();
        ui.add_space(4.);
        let reading = self
            .playback
            .as_ref()
            .filter(|b| *b.text == *self.text)
            .map(|b| ((b.id, b.current()), b.reading(), b.silent()));
        let highlight = reading.as_ref().filter(|(_, _, silent)| !silent).map(|(_, range, _)| range.clone());
        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| {
            let job = layout_text(buffer.as_str(), highlight.clone(), p, width);
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let output = TextEdit::multiline(&mut self.text)
                .id(id)
                .frame(Frame::NONE)
                .hint_text("Collez ou écrivez le texte à lire")
                .desired_width(f32::INFINITY)
                .min_size(ui.available_size())
                .layouter(&mut layouter)
                .show(ui);
            badges::interact(ui, &output);
            if let Some((position, range, _)) = reading
                && self.scrolled_to != Some(position)
                && range.end <= self.text.len()
            {
                self.scrolled_to = Some(position);
                let cursor = |byte: usize| {
                    let index = CCursor::new(self.text[..byte].chars().count());
                    output.galley.pos_from_cursor(index).translate(output.galley_pos.to_vec2())
                };
                ui.scroll_to_rect(cursor(range.start).union(cursor(range.end)).expand(24.0), None);
            }
        });
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_events();
        if let Some(t) = self.studio.toast {
            if t.elapsed() >= Duration::from_secs(5) {
                if matches!(self.notice, Some(Notice::Info(_))) {
                    self.notice = None;
                }
                self.studio.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs(5).saturating_sub(t.elapsed()));
            }
        }
        if self.playback.as_ref().is_some_and(Playback::finished) {
            self.playback = None;
        }
        if self.playback.as_ref().is_some_and(|b| !b.player.is_paused()) {
            // Pour suivre la phrase en cours de lecture.
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let p = &theme::colors(ui.visuals().dark_mode, self.studio.accent);
        let (toggle, stop, dropped) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::Enter),
                i.key_pressed(Key::Escape),
                i.raw.dropped_files.first().map(|f| f.path().to_owned()),
            )
        });
        if toggle
            && matches!(self.studio.panel, studio::PanelKind::Closed)
            && (self.playback.is_some() || has_words(&self.text))
        {
            self.toggle();
        }
        if stop {
            if matches!(self.studio.panel, studio::PanelKind::Closed) {
                self.playback = None;
            } else {
                self.studio.close();
            }
        }
        if let Some(path) = dropped {
            self.open(&path);
        }

        let glass = self.studio.glass;
        let reduced = self.studio.reduced_motion;
        self.backdrop.update(frame, p, ui.visuals().dark_mode);
        self.backdrop.paint(ui, p, glass);
        let speed = if reduced {0.} else {0.22};
        if ui.style().animation_time != speed {
            ui.ctx().all_styles_mut(|style| style.animation_time = speed);
        }
        let compact = ui.available_width() < 840.;
        let margin = if compact {14} else {20};
        Panel::top("header").frame(Frame::NONE.inner_margin(Margin {left: margin, right: margin, top: 8, bottom: 10}))
            .show_separator_line(false).show(ui, |ui| {
            glass::card(p,glass,true).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| self.header(ui));
        });
        Panel::bottom("transport").frame(Frame::NONE.inner_margin(Margin::symmetric(margin, 12)))
            .show_separator_line(false).show(ui, |ui| self.transport(ui,p));
        let mut expanded = !self.studio.focus;
        let panel = Panel::right("settings")
            .frame(Frame::NONE.inner_margin(Margin { left: 6, right: margin, top: 0, bottom: 0 }))
            .resizable(false).drag_to_open(false).show_separator_line(false)
            .exact_size(if compact { 306. } else { 360. });
        let contents = |ui: &mut Ui| {
            glass::card(p,glass,false).inner_margin(Margin::symmetric(15,12)).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.spacing_mut().scroll.floating_allocated_width = 8.;
                ui.spacing_mut().scroll.bar_width = 6.;
                ui.spacing_mut().scroll.floating_width = 3.;
                ScrollArea::vertical().show(ui, |ui| self.settings(ui, p));
            });
        };
        if !reduced {
            panel.show_collapsible(ui, &mut expanded, contents);
        } else if expanded { panel.show(ui, contents); }
        CentralPanel::default().frame(Frame::NONE.inner_margin(Margin {
            left: margin, right: if self.studio.focus {margin} else {8}, top: 0, bottom: 0
        })).show(ui, |ui| {
            glass::card(p,glass,false).inner_margin(Margin::symmetric(if compact {13} else {20},16))
                .show(ui, |ui| self.editor(ui,p));
        });
        self.notifications(ui,p);
        self.studio_window(ui.ctx());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if let Ok(data) = serde_json::to_string(&self.studio) {
            storage.set_string("studio", data);
        }
        storage.set_string("text", self.text.clone());
        storage.set_string("voice", VOICES[self.voice.speaker as usize].into());
        storage.set_string("lang", self.voice.lang.into());
        storage.set_string("speed", self.voice.speed.to_string());
        storage.set_string("steps", self.voice.steps.to_string());
        storage.set_string("timecodes", if self.follow_timecodes { "oui" } else { "non" }.into());
    }
}

fn too_long(count: usize) -> String {
    match count {
        1 => "1 texte trop long".into(),
        _ => format!("{count} textes trop longs"),
    }
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn percent(value: f32) -> String {
    format!("{:.0} %", value * 100.)
}

/// Donne un nom lisible (infobulle et lecteurs d'écran) à un bouton qui n'a qu'un symbole.
fn named(response: egui::Response, name: &str) -> egui::Response {
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response.on_hover_text(name)
}

fn layout_text(text: &str, highlight: Option<Range<usize>>, p: &Palette, width: f32) -> LayoutJob {
    let format = |color: Color32, background: Color32| TextFormat {
        font_id: FontId::proportional(17.0),
        line_height: Some(27.0),
        color,
        background,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let reading = highlight.filter(|r| r.end <= text.len()).unwrap_or(0..0);
    let directions = directions::find(text);
    let mut cuts = vec![0, reading.start, reading.end, text.len()];
    cuts.extend(directions.iter().flat_map(|d| [d.range.start, d.range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let mut directions = directions.into_iter().peekable();
    for part in cuts.windows(2).map(|w| w[0]..w[1]) {
        while directions.next_if(|d| d.range.end <= part.start).is_some() {}
        let direction = directions.peek().filter(|d| d.range.contains(&part.start));
        let style = match direction {
            Some(d) => badge_style(d, text, p).unwrap_or_else(|| format(p.muted, Color32::TRANSPARENT)),
            None if reading.contains(&part.start) => format(p.ink, p.reading),
            None => format(p.ink, Color32::TRANSPARENT),
        };
        job.append(&text[part], 0.0, style);
    }
    if job.sections.is_empty() {
        job.append("", 0.0, format(p.ink, Color32::TRANSPARENT));
    }
    job
}

enum BadgeKind {
    Voice(usize),
    Accent(usize),
    Normal,
}

fn badge_kind(d: &Direction, text: &str) -> Option<BadgeKind> {
    if let Some(lead) = d.lead {
        return Some(BadgeKind::Accent(if lead.breath { 2 } else { 5 }));
    }
    let tag = &text[d.range.clone()];
    if let Some(id) = directions::speaker(tag) {
        return Some(BadgeKind::Voice(id as usize));
    }
    match tag[1..tag.len() - 1].trim().to_lowercase().as_str() {
        "appuyer" => Some(BadgeKind::Accent(3)),
        "ton complice" => Some(BadgeKind::Accent(1)),
        "normal" => Some(BadgeKind::Normal),
        _ => None,
    }
}

// Le fond appartient à la section de texte, pour conserver la sélection et les indices du script.
fn badge_style(d: &Direction, text: &str, p: &Palette) -> Option<TextFormat> {
    let dark = p.canvas.r() < 128;
    let color = match badge_kind(d, text)? {
        BadgeKind::Voice(id) => theme::speaker_color(dark, id),
        BadgeKind::Accent(i) => theme::colors(dark, i).accent,
        BadgeKind::Normal => p.muted,
    };
    Some(TextFormat {
        font_id: FontId::proportional(15.0),
        line_height: Some(27.0),
        valign: Align::Center,
        color,
        background: color.gamma_multiply(if dark { 0.15 } else { 0.09 }),
        background_stroke: egui::Stroke::new(1.0, color.gamma_multiply(0.35)),
        background_margin: Margin::symmetric(7, 1),
        background_corner_radius: 7.into(),
        expand_bg: 0.0,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::time::Instant;

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn glass_preferences_and_controls() {
        let mut h = harness(egui::Theme::Light);
        h.state_mut().studio.volume = 0.63;
        h.step();
        h.get_by_label("Couper le son").click();
        h.run_steps(3);
        assert_eq!(h.state().studio.volume, 0.);
        h.get_by_label("Rétablir le son").click();
        h.run_steps(3);
        assert_eq!(h.state().studio.volume, 0.63);
        h.get_by_label("Mode concentration").click();
        h.run_steps(25);
        assert!(h.state().studio.focus);
        capture(&mut h,"focus.png");
        h.get_by_label("Préférences").click();
        h.run_steps(20);
        h.get_by_label("Effets de transparence").click();
        h.run_steps(3);
        h.get_by_label("Réduire les animations").click();
        h.run_steps(3);
        assert!(!h.state().studio.glass && h.state().studio.reduced_motion);
        h.key_press(Key::Escape);
        h.run_steps(5);
        h.get_by_label("Mode concentration").click();
        h.run_steps(3);
        assert!(!h.state().studio.focus);
        h.get_by_label("Écouter Léa");
        capture(&mut h,"opaque.png");
    }

    #[test]
    fn badges_preserve_script_and_reading() {
        let text = "[voix Léa] Salut [pause 1 s] [respiration] [note] fin";
        for dark in [false, true] {
            let p = theme::colors(dark, 0);
            let job = layout_text(text, Some(0..text.len()), &p, 300.);
            assert_eq!(job.text, text);
            let badges: Vec<_> = job.sections.iter().filter(|s| s.format.background_margin.left > 0).collect();
            assert_eq!(badges.len(), 3);
            assert_ne!(badges[0].format.background, badges[1].format.background);
            assert_ne!(badges[1].format.background, badges[2].format.background);
            assert_eq!(job.sections.last().unwrap().format.background, p.reading);
        }
    }

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn badge_click_and_delete() {
        let mut h = harness(egui::Theme::Dark);
        h.state_mut().text = "[voix Léa] Tu entends la pluie ? [pause 2 s]\n\n[ton complice] Écoute. [respiration] On dirait…\n\n[appuyer] Un orage ! [normal] On rentre ?".into();
        h.step();
        h.step();
        capture(&mut h, "indications.png");
        let click = |h: &mut Harness<'static, App>, x, y| {
            let pos = egui::pos2(x, y);
            h.hover_at(pos);
            h.step();
            h.drag_at(pos);
            h.step();
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
            h.step();
            h.step();
        };
        click(&mut h, 99., 210.);
        capture(&mut h, "selection.png");
        h.get_by_label("×  Supprimer");
        h.key_press(Key::Delete);
        h.step();
        h.step();
        assert!(h.state().text.contains("\n\nÉcoute. [respiration]"));
        click(&mut h, 80., 156.);
        h.get_by_label("×  Supprimer").click();
        h.step();
        h.step();
        assert!(h.state().text.starts_with("Tu entends"));
        click(&mut h, 75., 265.);
        h.key_press(Key::Backspace);
        h.step();
        h.step();
        assert!(h.state().text.ends_with("\n\nUn orage ! [normal] On rentre ?"));
    }

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn render_badges() {
        for (theme, name) in [(egui::Theme::Dark, "badges.png"), (egui::Theme::Light, "badges-light.png")] {
            let mut h = harness(theme);
            h.state_mut().text = "[voix Léa] Tu entends la pluie ? [pause 2 s]\n\n[voix Hugo] [respiration] Oui, l’orage approche.\n\n[voix Jade] Rentrez vite, le café est prêt !".into();
            h.step();
            h.step();
            capture(&mut h, name);
        }
    }

    pub(super) fn harness(theme: egui::Theme) -> Harness<'static, App> {
        let mut harness = Harness::builder()
            .with_size(vec2(980.0, 680.0))
            .with_theme(theme)
            .wgpu()
            .build_eframe(|cc| App::new(cc, None));
        wait(&mut harness, Duration::from_secs(20), App::ready);
        harness
    }

    pub(super) fn wait(harness: &mut Harness<'static, App>, limit: Duration, done: impl Fn(&App) -> bool) {
        let started = Instant::now();
        while !done(harness.state()) {
            assert!(started.elapsed() < limit, "délai dépassé");
            std::thread::sleep(Duration::from_millis(20));
            harness.step();
        }
        harness.step();
    }

    pub(super) fn capture(harness: &mut Harness<'static, App>, name: &str) {
        if let Ok(dir) = std::env::var("VOIX_CAPTURES") {
            harness.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
        }
    }

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn avatar_and_editor_controls() {
        let mut h = harness(egui::Theme::Dark);
        capture(&mut h, "studio.png");
        for (index, name) in crate::avatars::NAMES.iter().enumerate() {
            h.get_by_label(&format!("{name} · {}", VOICES[index])).click();
            h.step();
            h.step();
            assert_eq!(h.state().voice.speaker, index as i32);
        }
        h.get_by_label("＋ Pause").click();
        h.step();
        h.step();
        h.get_by_label("＋ Respiration").click();
        h.step();
        h.step();
        assert!(h.state().text.contains("[pause 1 s] [respiration] "));
        h.set_size(vec2(720., 520.));
        h.step();
        h.step();
        capture(&mut h, "compact.png");
    }

    /// Émet du son : `cargo test --release -- --ignored`
    #[test]
    #[ignore = "nécessite le modèle vocal, une carte graphique et une sortie audio"]
    fn plays_pauses_and_changes_voice() {
        let mut h = harness(egui::Theme::Light);
        capture(&mut h, "repos.png");

        h.get_by_label("Lire").click();
        h.step();
        wait(&mut h, Duration::from_secs(10), |a| a.playback.as_ref().is_some_and(|b| !b.received.is_empty()));
        capture(&mut h, "lecture.png");

        h.get_by_label("Pause").click();
        h.step();
        h.step();
        assert!(h.state().playback.as_ref().unwrap().player.is_paused());
        capture(&mut h, "pause.png");

        // Changer de voix en pause relance le même passage, toujours en pause.
        let before = h.state().playback.as_ref().unwrap().id;
        h.get_by_label("Noé · M2").click();
        h.step();
        h.step();
        let playback = h.state().playback.as_ref().unwrap();
        assert!(playback.id > before && playback.player.is_paused());
        assert_eq!(h.state().voice.speaker, 6);

        h.get_by_label("Phrase suivante");
        h.get_by_label("Reprendre").click();
        h.step();
        wait(&mut h, Duration::from_secs(40), |a| a.playback.is_none());
        assert!(h.state().notice.is_none());

        h.state_mut().text = "00:00   [Toits de Lyon • Démarrer à voix basse, accélérer sur les trois sons.]\nCinq heures du matin. Vous dormez encore ? [pause 1 s] Écoutez. [respiration] Un moteur démarre.\n\n00:12   [Marché]\nBonjour à tous.".into();
        h.step();
        h.get_by_label("Lire").click();
        h.step();
        wait(&mut h, Duration::from_secs(10), |a| {
            a.playback.as_ref().is_some_and(|b| !b.received.is_empty() && !b.silent())
        });
        let reading = h.state().playback.as_ref().unwrap().reading();
        assert_eq!(&h.state().text[reading], "Cinq heures du matin. Vous dormez encore ?");
        capture(&mut h, "script.png");
    }

    #[test]
    #[ignore = "nécessite le modèle vocal, une carte graphique et une sortie audio"]
    fn follows_timecodes() {
        let mut h = harness(egui::Theme::Light);
        let srt = "1\n01:00:01,000 --> 01:00:02,500\nBonjour.\n\n2\n01:00:04,000 --> 01:00:06,000\nVoici la suite.\n\n3\n01:00:07,000 --> 01:00:07,500\nEt cette phrase est bien trop longue pour une demi-seconde.\n\n4\n01:00:08,000 --> 01:00:09,000\nFin.\n";
        let file = std::env::temp_dir().join(format!("voix-naturelle-{}.srt", std::process::id()));
        std::fs::write(&file, srt).unwrap();
        h.state_mut().open(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(h.state().text.starts_with("00:01 Bonjour.\n00:04 Voici la suite.\n00:07 "));
        h.step();
        let started = Instant::now();
        h.get_by_label("Lire").click();
        h.step();
        wait(&mut h, Duration::from_secs(10), |a| a.playback.as_ref().is_some_and(|b| !b.received.is_empty()));
        // La lecture attend le premier timecode, une seconde après le début.
        assert!(h.state().playback.as_ref().unwrap().clock() < 1.0);
        assert!(h.state().playback.as_ref().unwrap().silent());
        wait(&mut h, Duration::from_secs(10), |a| a.playback.as_ref().is_some_and(|b| b.current() == 1 && !b.silent()));
        let playback = h.state().playback.as_ref().unwrap();
        assert!((playback.clock() - 4.0).abs() < 0.3, "{}", playback.clock());
        assert!((started.elapsed().as_secs_f64() - 4.0).abs() < 2.0);
        assert_eq!(playback.too_long, 1);
        capture(&mut h, "timecodes.png");

        // Sans suivi, le même passage reprend aussitôt.
        h.get_by_label("Suivre les timecodes").click();
        h.step();
        h.step();
        let playback = h.state().playback.as_ref().unwrap();
        assert!(!playback.timed() && playback.current() == 1);
        h.get_by_label("Arrêter").click();
        h.step();
        h.step();
        assert!(h.state().playback.is_none());
    }

    #[test]
    #[ignore = "nécessite le modèle vocal et une carte graphique"]
    fn exports_wav() {
        let mut h = harness(egui::Theme::Dark);
        capture(&mut h, "sombre.png");
        let path = std::env::temp_dir().join(format!("voix-naturelle-{}.wav", std::process::id()));
        h.state_mut().export_to(path.clone());
        wait(&mut h, Duration::from_secs(30), |a| a.export.is_none());
        capture(&mut h, "export.png");
        let size = std::fs::metadata(&path).unwrap().len();
        std::fs::remove_file(&path).unwrap();
        assert!(size > 44 + 2 * 44_100, "fichier trop court : {size} octets");
    }
}
