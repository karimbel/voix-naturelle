//! Fonds sonores synthétisés localement. La même boucle sert à l'écoute et au WAV.
use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

pub const NAMES: [&str; 4] = ["Aucune", "Pluie", "Forêt", "Café"];

#[derive(Clone, Default)]
pub struct Bed {
    data: Arc<[f32]>,
    gain: f32,
}

impl Bed {
    pub fn new(kind: usize, level: f32, rate: u32) -> Self {
        static LOOPS: [OnceLock<Arc<[f32]>>; 3] = [const { OnceLock::new() }; 3];
        if kind == 0 {
            return Self::default();
        }
        let data = LOOPS[kind - 1].get_or_init(|| generate(kind, rate)).clone();
        Self { data, gain: level }
    }

    pub fn active(&self) -> bool {
        !self.data.is_empty()
    }

    pub fn mix(&self, index: usize, speech: f32) -> f32 {
        if !self.active() {
            return speech;
        }
        (speech + self.gain * self.data[index % self.data.len()]).clamp(-1., 1.)
    }
}

fn generate(kind: usize, rate: u32) -> Arc<[f32]> {
    let mut seed = 391_u32;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let r = rate as f32;
    let mut out = vec![0.; rate as usize * 18];
    let (mut low, mut mid) = (0., 0.);
    for (i, sample) in out.iter_mut().enumerate() {
        let noise = rand() * 2. - 1.;
        low += (noise - low) * 0.012;
        mid += (noise - mid) * 0.24;
        let t = i as f32 / r;
        *sample = match kind {
            1 => 0.24 * mid + 0.035 * noise,
            2 => (low + 0.045 * mid) * (0.55 + 0.22 * (t * 1.4).sin()),
            _ => 0.65 * low + 0.05 * mid,
        };
    }
    // Gouttes, gazouillis ou brouhaha de voix synthétiques ponctué de tintements.
    let events = [0, 1500, 24, 370][kind];
    for event in 0..events {
        let start = (rand() * 17.3 * r) as usize;
        let bell = kind == 3 && event % 32 == 0;
        let (hz, duration, gain) = match kind {
            1 => (550. + 2700. * rand(), 0.035, 0.055),
            2 => (2100. + 1500. * rand(), 0.14 + 0.16 * rand(), 0.045),
            _ if bell => (1550. + 1000. * rand(), 0.32, 0.08),
            _ => (95. + 140. * rand(), 0.14 + 0.38 * rand(), 0.015),
        };
        let mut phase = 0.;
        let sweep = rand() - 0.5;
        for (i, sample) in out[start..].iter_mut().take((duration * r) as usize).enumerate() {
            let x = i as f32 / (duration * r);
            let bend = if bell { 0. } else { sweep * x * 0.4 + 0.03 * (x * 11.).sin() };
            phase += TAU * hz * (1. + bend) / r;
            let env = if kind == 1 || bell { (-6. * x).exp() } else { (x * TAU * 0.5).sin().powi(2) };
            *sample += gain * env * (phase.sin() + 0.5 * (phase * 2.).sin() + 0.25 * (phase * 3.).sin());
        }
    }
    let last = out.len() - 1;
    for i in 0..256 {
        out[i] *= i as f32 / 256.;
        out[last - i] *= i as f32 / 256.;
    }
    out.into()
}

#[test]
fn local_beds_are_audible_and_bounded() {
    assert_eq!(Bed::default().mix(42, 0.3), 0.3);
    for kind in 1..=3 {
        let bed = Bed::new(kind, 0.4, 44100);
        assert!(bed.data.iter().all(|v| v.is_finite()));
        assert!(bed.data.iter().any(|v| v.abs() > 0.02));
        assert_eq!(bed.mix(77, 0.), bed.mix(77 + bed.data.len(), 0.));
        assert!(bed.mix(12, 1.).abs() <= 1.);
    }
}
