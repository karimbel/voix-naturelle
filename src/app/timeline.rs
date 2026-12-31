use super::*;

struct Clip {
    start: usize,
    audio: Arc<Passage>,
    peaks: Vec<f32>,
    mouth: Vec<f32>,
}

pub(super) struct Track {
    rate: NonZero<u32>,
    clips: Vec<Clip>,
    length: usize,
    seek: (usize, f64),
    bed: Bed,
}

impl Track {
    pub fn new(rate: NonZero<u32>, bed: Bed) -> Self {
        Self { rate, clips: Vec::new(), length: 0, seek: (0, 0.), bed }
    }

    fn source(&self, clip: &Clip, position: usize) -> PassageSource {
        PassageSource {
            passage: clip.audio.clone(),
            start: clip.start,
            bed: self.bed.clone(),
            position,
            sample_rate: self.rate,
        }
    }

    pub fn push(&mut self, player: &Player, audio: Passage, mouth: Vec<f32>) {
        let peaks = audio
            .samples
            .chunks(self.rate.get() as usize / 50)
            .map(|s| s.iter().fold(0f32, |v, x| v.max(x.abs())))
            .collect();
        let clip = Clip { start: self.length, audio: Arc::new(audio), peaks, mouth };
        self.length += clip.audio.before + clip.audio.samples.len();
        player.append(self.source(&clip, 0));
        self.clips.push(clip);
    }

    pub fn offset(&self, index: usize) -> f64 {
        if self.seek.0 == index { self.seek.1 } else { 0. }
    }

    fn duration(&self) -> f64 {
        self.length as f64 / self.rate.get() as f64
    }

    fn peak(&self, seconds: f64) -> f32 {
        let at = (seconds * self.rate.get() as f64) as usize;
        let n = self.clips.partition_point(|c| c.start <= at);
        if n == 0 || at >= self.length {
            return 0.;
        }
        let c = &self.clips[n - 1];
        let Some(i) = at.checked_sub(c.start + c.audio.before) else { return 0. };
        c.peaks.get(i / (self.rate.get() as usize / 50)).copied().unwrap_or(0.)
    }
}

impl Playback {
    pub(super) fn seek_to(&mut self, seconds: f64) {
        let track = &mut self.track;
        let at = (seconds * track.rate.get() as f64) as usize;
        if at >= track.length {
            return;
        }
        let index = track.clips.partition_point(|c| c.start <= at) - 1;
        let offset = at - track.clips[index].start;
        track.seek = (index, offset as f64 / track.rate.get() as f64);
        let player = Player::connect_new(self._sink.mixer());
        player.set_volume(self.player.volume());
        if self.player.is_paused() {
            player.pause();
        }
        self.player = player;
        for (i, clip) in track.clips[index..].iter().enumerate() {
            self.player.append(track.source(clip, if i == 0 { offset } else { 0 }));
        }
    }
}

pub(super) fn estimate(text: &str, parts: &[Segment], speed: f32) -> f64 {
    let origin = timecode::base(parts);
    let mut end = 0_f64;
    let clean = directions::blank(text);
    for (i, s) in parts.iter().enumerate() {
        let words = &clean[s.range.clone()];
        let units = (words.split_whitespace().count() as f64).max(words.chars().count() as f64 / 7.);
        if let Some(t) = s.start {
            end = end.max(t - origin);
        }
        let gap = if i == 0 || s.start.is_some() {
            0.
        } else if parts[i - 1].ends_paragraph {
            0.75
        } else {
            0.35
        };
        end += s.lead.pause.unwrap_or(gap / speed as f64) + if s.lead.breath { 0.5 } else { 0. };
        end += units * 0.4 / speed as f64;
    }
    end
}

fn clock(seconds: f64) -> String {
    let n = seconds as u64;
    format!("{:02}:{:02}", n / 60, n % 60)
}

impl App {
    pub(super) fn active_voice(&self) -> usize {
        self.playback
            .as_ref()
            .map(|b| b.segments[b.current()].speaker.unwrap_or(b.speaker))
            .unwrap_or(self.voice.speaker) as usize
    }

    pub(super) fn motion(&self) -> Option<f32> {
        if self.studio.reduced_motion {return None;}
        let b = self.playback.as_ref()?;
        if b.player.is_paused() || b.player.empty() {
            return None;
        }
        let clip = b.track.clips.get(b.played())?;
        let t = b.position() - clip.audio.before as f64 / b.track.rate.get() as f64;
        if t < 0. {
            return Some(0.);
        }
        let i = (t * 50.) as usize;
        let at = |i| clip.mouth.get(i).copied().unwrap_or(0.);
        Some(0.25 * at(i.saturating_sub(1)) + 0.5 * at(i) + 0.25 * at(i + 1))
    }

    pub(super) fn estimate_duration(&self, text: &str, parts: &[Segment]) -> f64 {
        if parts.is_empty() {
            return 0.;
        }
        estimate(text, parts, self.studio.mode.speed(self.voice.speed)) + self.studio.effect.tail()
    }

    pub(super) fn timeline(&mut self, ui: &mut Ui, p: &Palette) {
        let key = (self.voice.speed, self.follow_timecodes, self.studio.mode, self.studio.effect);
        if self.cues.text != self.text || self.cues.key != key {
            self.cues.update(&self.text);
            self.cues.estimate = self.estimate_duration(&self.text, &self.segments(&self.text, 0));
            self.cues.key = key;
        }
        let mut total = self.cues.estimate;
        let mut elapsed = 0.;
        let mut exact = false;
        if let Some(b) = &self.playback {
            elapsed = b.clock() - b.origin;
            exact = b.done;
            total = if exact { b.track.duration() } else { b.estimate.max(b.track.duration()) };
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(clock(elapsed)).small().color(p.muted));
            let (r, response) =
                ui.allocate_exact_size(vec2(ui.available_width() - 72., 23.), egui::Sense::click_and_drag());
            let n = (r.width() / 4.).max(1.) as usize;
            for i in 0..n {
                let t = total * i as f64 / n as f64;
                let peak = self.playback.as_ref().map_or(0., |b| {
                    (0..4).map(|k| b.track.peak(t + k as f64 * total / (4 * n) as f64)).fold(0., f32::max)
                });
                let color = if t < elapsed {
                    p.accent
                } else if peak > 0. {
                    p.muted
                } else {
                    p.line
                };
                let center = r.left_center() + vec2(i as f32 * r.width() / n as f32, 0.);
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(center, vec2(2.5, 4. + 21. * peak.sqrt().min(1.))),
                    2,
                    color,
                );
            }
            if self.playback.is_some() && total > 0. {
                let center = r.left_center()+vec2(r.width()*(elapsed/total).clamp(0.,1.) as f32,0.);
                ui.painter().circle_filled(center,7.,p.accent.gamma_multiply(0.19));
                ui.painter().circle_filled(center,4.,p.accent);
            }
            if let Some(b) = &mut self.playback
                && let Some(pos) = response.hover_pos()
            {
                let t = total * ((pos.x - r.left()) / r.width()).clamp(0., 1.) as f64;
                if t < b.track.duration() {
                    let seek = response.clicked() || response.drag_stopped();
                    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(clock(t));
                    if seek {
                        b.seek_to(t);
                    }
                } else {
                    response.on_hover_text("Synthèse en cours…");
                }
            }
            let prefix = if exact { "" } else { "≈ " };
            ui.label(RichText::new(format!("{prefix}{}", clock(total.ceil()))).small().color(p.muted)).on_hover_text(
                if exact {
                    "Durée générée"
                } else {
                    "Estimation à 150 mots par minute, ajustée à la vitesse et aux pauses"
                },
            );
        });
    }
}

#[test]
fn duration_with_pause() {
    let text = "Bonjour [pause 2 s] Hugo";
    let parts = timecode::segments(text);
    assert!((estimate(text, &parts, 1.) - 2.8).abs() < 0.01);
    assert!(estimate(text, &parts, 1.5) < 2.8);
}
