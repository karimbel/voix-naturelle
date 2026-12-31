//! Réglages de diction et traitement mono, avant le mixage avec l'ambiance.
use crate::{engine::Passage, text::Segment};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Mode {
    #[default]
    Natural,
    Documentary,
    Podcast,
    Tale,
    Ad,
    Trailer,
}

impl Mode {
    pub const ALL: [Self; 6] = [Self::Natural, Self::Documentary, Self::Podcast, Self::Tale, Self::Ad, Self::Trailer];

    // Débit relatif et pauses de phrase / paragraphe en secondes à vitesse normale.
    fn parameters(self) -> (&'static str, f32, f64, f64) {
        match self {
            Self::Natural => ("Naturelle", 1., 0.35, 0.75),
            Self::Documentary => ("Documentaire", 0.94, 0.44, 0.90),
            Self::Podcast => ("Podcast", 1.05, 0.26, 0.52),
            Self::Tale => ("Conte", 0.88, 0.55, 1.05),
            Self::Ad => ("Publicité", 1.16, 0.18, 0.36),
            Self::Trailer => ("Bande-annonce", 0.91, 0.75, 1.35),
        }
    }

    pub fn label(self) -> &'static str {
        self.parameters().0
    }
    pub fn speed(self, base: f32) -> f32 {
        (base * self.parameters().1).clamp(0.5, 1.8)
    }

    pub fn pace(self, parts: &mut [Segment], base: f32) {
        if self == Self::Natural {
            return;
        }
        let (_, _, sentence, paragraph) = self.parameters();
        for i in 1..parts.len() {
            let gap = if parts[i - 1].ends_paragraph { paragraph } else { sentence };
            let part = &mut parts[i];
            if part.start.is_none() && !part.lead.breath && part.lead.pause.is_none() {
                part.lead.pause = Some(gap / f64::from(base));
            }
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Effect {
    #[default]
    Dry,
    Radio,
    Phone,
    Robot,
    Cathedral,
}

impl Effect {
    pub const ALL: [Self; 5] = [Self::Dry, Self::Radio, Self::Phone, Self::Robot, Self::Cathedral];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dry => "Aucun",
            Self::Radio => "Radio ancienne",
            Self::Phone => "Téléphone",
            Self::Robot => "Robot",
            Self::Cathedral => "Cathédrale",
        }
    }
    pub fn tail(self) -> f64 {
        if self == Self::Cathedral { 1.6 } else { 0. }
    }
}

pub struct Processor {
    effect: Effect,
    rate: u32,
    room: Vec<Delay>,
    started: bool,
}

impl Processor {
    pub fn new(effect: Effect, rate: u32) -> Self {
        let room = if effect == Effect::Cathedral {
            [37.1, 41.3, 43.7, 47.9, 53.1, 59.3, 13.7, 4.9].map(|ms| Delay::new(ms, rate)).into()
        } else {
            Vec::new()
        };
        Self { effect, rate, room, started: false }
    }

    pub fn process(&mut self, p: &mut Passage, last: bool) {
        let rate = self.rate as f32;
        match self.effect {
            Effect::Dry => (),
            Effect::Radio | Effect::Phone => {
                let phone = self.effect == Effect::Phone;
                let (lo, hi, drive, gain) = if phone { (400., 2950., 1.8, 0.78) } else { (180., 4200., 3.6, 0.48) };
                let coeff = |hz: f32| 1. - (-TAU * hz / rate).exp();
                let (a, b) = (coeff(lo), coeff(hi));
                let (mut bass, mut low, mut smooth) = (0., 0., 0.);
                for (i, x) in p.samples.iter_mut().enumerate() {
                    bass += a * (*x - bass);
                    low += b * (*x - bass - low);
                    smooth += b * (low - smooth);
                    let color = if phone { 1. } else { 1. + 0.06 * (TAU * 5.2 * i as f32 / rate).sin() };
                    *x = (smooth * drive).tanh() * gain * color;
                }
            }
            Effect::Robot => {
                for (i, x) in p.samples.iter_mut().enumerate() {
                    let carrier = (TAU * 79. * i as f32 / rate).sin();
                    *x = (*x * (0.32 + 1.12 * carrier)).tanh();
                }
            }
            Effect::Cathedral => {
                let tail = (self.effect.tail() * f64::from(self.rate)) as usize;
                if self.started {
                    // L'écho occupe le silence existant sans décaler le prochain timecode.
                    p.echo = (0..p.before.min(tail)).map(|_| self.reverb(0.)).collect();
                    if p.before > tail {
                        for d in &mut self.room {
                            d.clear();
                        }
                    }
                }
                self.started = true;
                for x in &mut p.samples {
                    *x = self.reverb(*x);
                }
                if last {
                    p.samples.extend((0..tail).map(|i| self.reverb(0.) * (1. - i as f32 / tail as f32)));
                }
            }
        }
    }

    fn reverb(&mut self, x: f32) -> f32 {
        // Six filtres en peigne amortis puis deux diffuseurs passe-tout.
        let (combs, diffuse) = self.room.split_at_mut(6);
        let mut wet = 0.;
        for d in combs {
            let y = d.buf[d.pos];
            d.low += 0.58 * (y - d.low);
            d.write(x + d.low * 0.80);
            wet += y / 6.;
        }
        for d in diffuse {
            let y = d.buf[d.pos] - 0.56 * wet;
            d.write(wet + 0.56 * y);
            wet = y;
        }
        (0.83 * x + 0.63 * wet).clamp(-1., 1.)
    }
}

struct Delay {
    buf: Vec<f32>,
    pos: usize,
    low: f32,
}
impl Delay {
    fn new(ms: f32, rate: u32) -> Self {
        Self { buf: vec![0.; ((ms * rate as f32 / 1000.) as usize).max(1)], pos: 0, low: 0. }
    }
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
    }
    fn clear(&mut self) {
        self.buf.fill(0.);
        self.low = 0.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effects_preserve_timing_and_dry_audio() {
        let original: Vec<_> = (0..5000).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
        let mut results = Vec::new();
        for effect in Effect::ALL {
            let mut processor = Processor::new(effect, 44100);
            let mut p = Passage { samples: original.clone(), before: 600, echo: vec![], too_long: false };
            processor.process(&mut p, false);
            assert_eq!(p.before, 600);
            assert_eq!(p.samples.len(), original.len());
            assert_eq!(p.samples == original, effect == Effect::Dry);
            assert!(!results.contains(&p.samples));
            results.push(p.samples.clone());
            processor.process(&mut p, true);
            assert_eq!(p.echo.iter().any(|s| s.abs() > 0.0001), effect == Effect::Cathedral);
            assert_eq!(p.samples.len(), original.len() + (44100. * effect.tail()) as usize);
            assert!(p.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.));
        }
    }

    #[test]
    fn narration_respects_script() {
        for mode in Mode::ALL {
            let mut parts = crate::timecode::segments("00:00 Bonjour.\nSalut ! [pause 2 s] Merci.\n00:12 Fin.");
            mode.pace(&mut parts, 1.);
            assert_eq!(parts[1].lead.pause.is_some(), mode != Mode::Natural);
            assert_eq!(parts[2].lead.pause, Some(2.));
            assert_eq!(parts[3].start, Some(12.));
            assert_eq!(parts[3].lead.pause, None);
        }
    }
}
