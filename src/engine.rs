//! Moteur vocal Supertonic 3 (via sherpa-onnx), exécuté dans son propre thread.

use crate::directions;
use crate::text::{self, Segment};
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsModelConfig,
    OfflineTtsSupertonicModelConfig,
};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

const MODEL_DIR: &str = "models/supertonic-3";
const SENTENCE_PAUSE: f32 = 0.35;
const PARAGRAPH_PAUSE: f32 = 0.75;
/// Silence gardé avant le timecode suivant.
const CUE_GAP: f64 = 0.08;
/// Vitesse maximale pour faire tenir un passage dans son créneau ; au-delà, on perd en clarté.
const MAX_SPEED: f32 = 1.8;
/// Dépassement toléré avant de signaler un passage comme trop long.
const LATE_TOLERANCE: f64 = 0.1;

/// Souffles tirés du modèle : sa balise `<breath>` donne tantôt un souffle, tantôt une syllabe
/// parasite. PCM 16 bits mono, à la fréquence du modèle.
const BREATHS: [[&[u8]; 3]; 2] = [
    [
        include_bytes!("../assets/souffle-femme-1.pcm"),
        include_bytes!("../assets/souffle-femme-2.pcm"),
        include_bytes!("../assets/souffle-femme-3.pcm"),
    ],
    [
        include_bytes!("../assets/souffle-homme-1.pcm"),
        include_bytes!("../assets/souffle-homme-2.pcm"),
        include_bytes!("../assets/souffle-homme-3.pcm"),
    ],
];
/// Silence avant et après une respiration.
const BREATH_GAP: f32 = 0.12;
/// Environ dix minutes d'audio gardées en mémoire pour les relectures et l'export.
const CACHE_SAMPLES: usize = 10 * 60 * 44_100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub speaker: i32,
    pub speed: f32,
    pub steps: i32,
    pub lang: &'static str,
}

pub struct Request {
    pub effect: crate::sound::Effect,
    pub id: u64,
    pub text: Arc<str>,
    pub segments: Vec<Segment>,
    pub voice: Voice,
    /// Position de départ sur la ligne de temps, en secondes.
    pub origin: f64,
    pub cancel: Arc<AtomicBool>,
}

/// Un passage synthétisé.
pub struct Passage {
    /// Réverbération du passage précédent pendant le silence initial.
    pub echo: Vec<f32>,
    /// Silence à respecter avant la parole, en échantillons.
    pub before: usize,
    pub samples: Vec<f32>,
    /// Le passage déborde de son créneau, même accéléré.
    pub too_long: bool,
}

pub enum Event {
    Ready { sample_rate: u32 },
    Failed(String),
    Chunk { id: u64, passage: Passage, mouth: Vec<f32> },
    Done { id: u64 },
    Error { id: u64, message: String },
}

pub struct Engine {
    requests: Sender<Request>,
    pub events: Receiver<Event>,
}

impl Engine {
    /// `wake` est appelé après chaque événement, pour réveiller l'interface.
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, inbox) = channel::<Request>();
        let (outbox, events) = channel();
        std::thread::spawn(move || {
            let send = |event| {
                let delivered = outbox.send(event).is_ok();
                wake();
                delivered
            };
            let mut synth = match Synthesizer::load() {
                Ok(synth) => synth,
                Err(message) => {
                    send(Event::Failed(message));
                    return;
                }
            };
            send(Event::Ready { sample_rate: synth.sample_rate });
            for request in inbox {
                run(&mut synth, &request, &send);
            }
        });
        Self { requests, events }
    }

    pub fn submit(&self, request: Request) {
        // Échoue seulement si le moteur n'a pas pu se charger, ce que l'interface affiche déjà.
        let _ = self.requests.send(request);
    }
}

fn run(synth: &mut Synthesizer, request: &Request, send: &impl Fn(Event) -> bool) {
    let id = request.id;
    let active = || !request.cancel.load(Ordering::Relaxed);
    if !active() {
        return;
    }
    let window = (synth.sample_rate as usize / 50).max(1);
    let mut fx = crate::sound::Processor::new(request.effect, synth.sample_rate);
    let mut remaining = request.segments.len();
    let result = synth.narrate(&request.text, &request.segments, request.voice, request.origin, |mut passage| {
        remaining -= 1;
        // Énergie de la voix sèche par tranches de 20 ms. L'écho ne doit pas animer les lèvres.
        let mouth = passage.samples.chunks(window).map(|samples| {
            let rms = (samples.iter().map(|x| x*x).sum::<f32>() / samples.len() as f32).sqrt();
            ((rms - 0.006) * 7.).clamp(0., 1.)
        }).collect();
        fx.process(&mut passage, remaining == 0);
        send(Event::Chunk { id, passage, mouth }) && active()
    });
    match result {
        Ok(()) => send(Event::Done { id }),
        Err(message) => send(Event::Error { id, message }),
    };
}

type CacheKey = (String, i32, u32, i32, &'static str);

pub struct Synthesizer {
    tts: OfflineTts,
    pub sample_rate: u32,
    cache: HashMap<CacheKey, Vec<f32>>,
    cached_samples: usize,
}

impl Synthesizer {
    pub fn load() -> Result<Self, String> {
        let dir = find_model_dir().ok_or_else(|| {
            format!("Modèle vocal introuvable : placez le dossier « {MODEL_DIR} » à côté de l'application.")
        })?;
        let file = |name: &str| -> Result<Option<String>, String> {
            let path = dir.join(name);
            if path.is_file() {
                Ok(Some(path.to_string_lossy().into_owned()))
            } else {
                Err(format!("Modèle vocal incomplet : {} est absent.", path.display()))
            }
        };
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
        let config = OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                supertonic: OfflineTtsSupertonicModelConfig {
                    duration_predictor: file("duration_predictor.int8.onnx")?,
                    text_encoder: file("text_encoder.int8.onnx")?,
                    vector_estimator: file("vector_estimator.int8.onnx")?,
                    vocoder: file("vocoder.int8.onnx")?,
                    tts_json: file("tts.json")?,
                    unicode_indexer: file("unicode_indexer.bin")?,
                    voice_style: file("voice.bin")?,
                },
                num_threads: threads as i32,
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = OfflineTts::create(&config)
            .ok_or("Le moteur vocal n'a pas pu charger le modèle.")?;
        let sample_rate = tts.sample_rate() as u32;
        Ok(Self { tts, sample_rate, cache: HashMap::new(), cached_samples: 0 })
    }

    /// Synthétise les passages dans l'ordre, en calant sur leur timecode ceux qui en ont un.
    /// S'arrête dès que `emit` renvoie `false`.
    pub fn narrate(
        &mut self,
        text: &str,
        segments: &[Segment],
        voice: Voice,
        origin: f64,
        mut emit: impl FnMut(Passage) -> bool,
    ) -> Result<(), String> {
        let text = &directions::blank(text);
        let words: Vec<String> = segments.iter().map(|s| text::clean(&text[s.range.clone()])).collect();
        let rate = f64::from(self.sample_rate);
        // Position en échantillons depuis `origin` : aucune dérive, même sur un long texte.
        let mut clock = 0;
        for (i, segment) in segments.iter().enumerate() {
            let voice = Voice { speaker: segment.speaker.unwrap_or(voice.speaker), ..voice };
            let earliest = match i {
                0 => clock + if segment.start.is_none() { self.requested_pause(segment) } else { 0 },
                _ => clock + self.pause_after(&segments[i - 1], segment, voice),
            };
            let begin = match segment.start {
                // Une pause placée avant le texte s'ajoute au timecode.
                Some(start) => {
                    let start = ((start - origin) * rate).round().max(0.0) as usize;
                    earliest.max(start + self.requested_pause(segment))
                }
                None => earliest,
            };
            let mut samples = self.breath(segment, voice, i);
            let deadline = deadline(&segments[i..]).map(|t| t - origin);
            let available = deadline.map(|end| {
                // Un long passage est lu en plusieurs parties, qui se partagent le créneau.
                let parts = 1 + segments[i + 1..].iter().take_while(|s| s.start.is_none()).count();
                let chars = |words: &[String]| words.iter().map(|w| w.chars().count()).sum::<usize>() as f64;
                let pauses: usize =
                    (i + 1..i + parts)
                        .map(|k| {
                            self.pause_after(&segments[k - 1], &segments[k], voice)
                                + self.breath(&segments[k], voice, k).len()
                        })
                        .sum();
                (end - (begin + samples.len() + pauses) as f64 / rate) * chars(&words[i..=i]) / chars(&words[i..i + parts])
            });
            samples.extend(self.speak_within(&words[i], voice, available)?);
            let last_part = segments.get(i + 1).is_none_or(|next| next.start.is_some());
            let end = begin + samples.len();
            let too_long = last_part && deadline.is_some_and(|d| end as f64 / rate > d + LATE_TOLERANCE);
            let passage = Passage { before: begin - clock, samples, too_long, echo: Vec::new() };
            clock = end;
            if !emit(passage) {
                break;
            }
        }
        Ok(())
    }

    fn pause_after(&self, previous: &Segment, next: &Segment, voice: Voice) -> usize {
        let seconds = if next.start.is_some() {
            CUE_GAP as f32
        } else if let Some(pause) = next.lead.pause {
            pause as f32
        } else if next.lead.breath {
            BREATH_GAP
        } else if previous.ends_paragraph {
            PARAGRAPH_PAUSE / voice.speed
        } else {
            SENTENCE_PAUSE / voice.speed
        };
        (seconds * self.sample_rate as f32) as usize
    }

    fn requested_pause(&self, segment: &Segment) -> usize {
        (segment.lead.pause.unwrap_or(0.0) * f64::from(self.sample_rate)) as usize
    }

    /// La respiration demandée avant un passage, suivie d'un court silence. Vide s'il n'y en a pas.
    fn breath(&self, segment: &Segment, voice: Voice, index: usize) -> Vec<f32> {
        if !segment.lead.breath {
            return Vec::new();
        }
        let takes = &BREATHS[usize::from(voice.speaker >= 5)];
        let take = takes[index % takes.len()];
        let mut samples: Vec<f32> =
            take.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();
        samples.resize(samples.len() + (BREATH_GAP * self.sample_rate as f32) as usize, 0.0);
        samples
    }

    /// Lit à la vitesse choisie, ou juste assez vite pour tenir dans `available` secondes.
    fn speak_within(&mut self, words: &str, voice: Voice, available: Option<f64>) -> Result<Vec<f32>, String> {
        let mut samples = self.speak(words, voice)?;
        let Some(available) = available else { return Ok(samples) };
        let fastest = MAX_SPEED.max(voice.speed);
        let mut speed = voice.speed;
        for _ in 0..3 {
            let duration = samples.len() as f64 / f64::from(self.sample_rate);
            if duration <= available || speed >= fastest {
                break;
            }
            let ratio = if available > 0.0 { (duration / available) as f32 } else { f32::INFINITY };
            // Par pas de 0,05, pour retrouver les mêmes passages dans le cache.
            speed = ((speed * ratio * 20.0).ceil() / 20.0).max(speed + 0.05).min(fastest);
            samples = self.speak(words, Voice { speed, ..voice })?;
        }
        Ok(samples)
    }

    fn speak(&mut self, words: &str, voice: Voice) -> Result<Vec<f32>, String> {
        let key = (words.to_owned(), voice.speaker, voice.speed.to_bits(), voice.steps, voice.lang);
        Ok(match self.cache.get(&key) {
            Some(samples) => samples.clone(),
            None => {
                let samples = self.generate(&key.0, voice)?;
                if self.cached_samples + samples.len() > CACHE_SAMPLES {
                    self.cache.clear();
                    self.cached_samples = 0;
                }
                self.cached_samples += samples.len();
                self.cache.insert(key, samples.clone());
                samples
            }
        })
    }

    fn generate(&self, words: &str, voice: Voice) -> Result<Vec<f32>, String> {
        let config = GenerationConfig {
            sid: voice.speaker,
            speed: voice.speed,
            num_steps: voice.steps,
            extra: Some(HashMap::from([("lang".to_owned(), voice.lang.into())])),
            ..Default::default()
        };
        let audio = self
            .tts
            .generate_with_config(words, &config, None::<fn(&[f32], f32) -> bool>)
            .filter(|audio| !audio.samples().is_empty())
            .ok_or_else(|| format!("Impossible de lire ce passage : « {words} »"))?;
        Ok(trim_silence(audio.samples(), self.sample_rate).to_vec())
    }
}

/// Moment où la parole doit s'arrêter : au timecode suivant ou, à défaut, à la fin indiquée.
fn deadline(segments: &[Segment]) -> Option<f64> {
    let next = segments[1..].iter().find_map(|s| s.start);
    next.map(|start| start - CUE_GAP).or_else(|| segments.iter().find_map(|s| s.end))
}

/// Le modèle entoure chaque passage d'environ une demi-seconde de silence : on ne garde qu'une
/// courte marge, pour que les pauses entre les phrases restent naturelles.
fn trim_silence(samples: &[f32], sample_rate: u32) -> &[f32] {
    const THRESHOLD: f32 = 0.004;
    let voiced = |s: &f32| s.abs() > THRESHOLD;
    let Some(first) = samples.iter().position(voiced) else { return samples };
    let last = samples.iter().rposition(voiced).unwrap_or(first);
    let margin = sample_rate as usize / 25;
    &samples[first.saturating_sub(margin)..(last + 1 + 2 * margin).min(samples.len())]
}

/// Cherche le modèle à côté de l'exécutable, puis dans ses dossiers parents (`target/release`).
fn find_model_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|dir| dir.join(MODEL_DIR)).find(|dir| dir.is_dir())
}

/// Fichier WAV 16 bits mono, écrit au fil de la synthèse dans un fichier temporaire voisin :
/// le fichier choisi n'est remplacé qu'une fois l'enregistrement complet.
pub struct WavWriter {
    path: PathBuf,
    partial: PathBuf,
    file: Option<BufWriter<File>>,
    sample_rate: u32,
    samples: u64,
    pub bed: crate::ambience::Bed,
}

impl WavWriter {
    pub fn create(path: PathBuf, sample_rate: u32) -> io::Result<Self> {
        let mut partial = path.clone().into_os_string();
        partial.push(".part");
        let partial = PathBuf::from(partial);
        let mut file = BufWriter::new(File::create(&partial)?);
        file.write_all(&[0; 44])?;
        Ok(Self { path, partial, file: Some(file), sample_rate, samples: 0, bed: Default::default() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&mut self, passage: &Passage) -> io::Result<()> {
        let Some(file) = &mut self.file else { return Ok(()) };
        let start = self.samples as usize;
        let filled = if self.bed.active() { passage.before } else { passage.echo.len() };
        for i in 0..filled {
            let sample = self.bed.mix(start + i, passage.echo.get(i).copied().unwrap_or_default());
            file.write_all(&((sample * i16::MAX as f32).round() as i16).to_le_bytes())?;
        }
        io::copy(&mut io::repeat(0).take((passage.before - filled) as u64 * 2), file)?;
        for (i, &dry) in passage.samples.iter().enumerate() {
            let sample = self.bed.mix(start + passage.before + i, dry);
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            file.write_all(&value.to_le_bytes())?;
        }
        self.samples += (passage.before + passage.samples.len()) as u64;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        let Some(file) = self.file.take() else { return Ok(()) };
        let data_len = u32::try_from(self.samples * 2)
            .ok()
            .filter(|len| *len <= u32::MAX - 36)
            .ok_or_else(|| io::Error::other("enregistrement trop long pour un fichier WAV"))?;
        let mut header = Vec::with_capacity(44);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(36 + data_len).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes()); // PCM
        header.extend_from_slice(&1u16.to_le_bytes()); // mono
        header.extend_from_slice(&self.sample_rate.to_le_bytes());
        header.extend_from_slice(&(self.sample_rate * 2).to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&data_len.to_le_bytes());
        let mut file = file.into_inner().map_err(|e| e.into_error())?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header)?;
        drop(file);
        std::fs::rename(&self.partial, &self.path)
    }
}

impl Drop for WavWriter {
    fn drop(&mut self) {
        // Export annulé ou en échec ; après un succès, le fichier temporaire n'existe plus.
        self.file = None;
        let _ = std::fs::remove_file(&self.partial);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_silence_around_speech() {
        let mut samples = vec![0.0; 1000];
        samples.extend([0.5; 100]);
        samples.extend([0.0; 1000]);
        assert_eq!(trim_silence(&samples, 1000).len(), 40 + 100 + 80);
        assert_eq!(trim_silence(&[0.0; 10], 1000).len(), 10);
        assert_eq!(trim_silence(&[0.5; 10], 1000).len(), 10);
    }

    /// Vérifie le calage réel : `cargo test --release -- --ignored`
    #[test]
    #[ignore = "nécessite le modèle vocal"]
    fn speech_starts_on_its_timecode() {
        let mut synth = Synthesizer::load().unwrap();
        let voice = Voice { speaker: 0, speed: 1.0, steps: 5, lang: "fr" };
        let text = "[00:02] Bonjour à tous.\n\
            [00:06] Cette phrase est un peu trop longue pour tenir à vitesse normale dans son créneau.\n\
            [00:10] Ici, tout va bien.\n\
            [00:14] Celle-ci ne peut vraiment pas tenir en une seule seconde, même en parlant très vite.\n\
            [00:15] La suite est donc décalée.\n\
            [00:30] Puis elle se recale.";
        let segments = crate::timecode::segments(text);
        let mut clock = 0;
        let mut starts = Vec::new();
        let mut late = Vec::new();
        synth
            .narrate(text, &segments, voice, 0.0, |passage| {
                clock += passage.before;
                starts.push(clock as f64 / 44_100.0);
                clock += passage.samples.len();
                late.push(passage.too_long);
                true
            })
            .unwrap();
        for (i, expected) in [(0, 2.0), (1, 6.0), (2, 10.0), (3, 14.0), (5, 30.0)] {
            assert!((starts[i] - expected).abs() < 0.001, "{starts:?}");
        }
        assert!(starts[4] > 15.5, "{starts:?}");
        assert_eq!(late, [false, false, false, true, false, false]);
    }

    #[test]
    #[ignore = "nécessite le modèle vocal"]
    fn pauses_and_breaths_are_played_where_written() {
        let mut synth = Synthesizer::load().unwrap();
        let voice = Voice { speaker: 1, speed: 1.0, steps: 5, lang: "fr" };
        let text = "[pause 1 s] Bonjour. [pause 2,5 s] Écoutez. [respiration] Un moteur démarre.\n00:15 [pause 1 s] Voilà.\n00:20 [respiration] Fin.";
        let segments = crate::timecode::segments(text);
        let mut passages = Vec::new();
        synth
            .narrate(text, &segments, voice, 0.0, |passage| {
                passages.push(passage);
                true
            })
            .unwrap();
        let seconds = |samples: usize| samples as f64 / 44_100.0;
        assert_eq!(passages.len(), 5);
        assert!((seconds(passages[0].before) - 1.0).abs() < 0.001);
        assert!((seconds(passages[1].before) - 2.5).abs() < 0.001);
        assert!((seconds(passages[2].before) - 0.12).abs() < 0.001);
        // Le passage commence par le souffle, bien plus discret que la voix, puis un court silence.
        let level = |s: &[f32]| s.iter().fold(0.0f32, |max, x| max.max(x.abs()));
        let breath = synth.breath(&segments[2], voice, 2).len();
        let gap = breath - 4_000..breath;
        assert!((0.01..0.15).contains(&level(&passages[2].samples[..gap.start])));
        assert_eq!(level(&passages[2].samples[gap]), 0.0);
        assert!(level(&passages[2].samples[breath..]) > 0.15);
        let mut clock = 0;
        let starts: Vec<f64> = passages
            .iter()
            .map(|p| {
                clock += p.before + p.samples.len();
                seconds(clock - p.samples.len())
            })
            .collect();
        assert!((starts[3] - 16.0).abs() < 0.001 && (starts[4] - 20.0).abs() < 0.001, "{starts:?}");
        assert!(passages.iter().all(|p| !p.too_long));
    }

    #[test]
    fn cancelled_recording_keeps_existing_file() {
        let path = std::env::temp_dir().join(format!("voix-wav-{}.wav", std::process::id()));
        std::fs::write(&path, b"ancien").unwrap();
        let passage = Passage { before: 10, samples: vec![0.5; 5], too_long: false, echo: Vec::new() };
        let mut wav = WavWriter::create(path.clone(), 44_100).unwrap();
        wav.write(&passage).unwrap();
        drop(wav);
        assert_eq!(std::fs::read(&path).unwrap(), b"ancien");

        let mut wav = WavWriter::create(path.clone(), 44_100).unwrap();
        wav.write(&passage).unwrap();
        wav.finish().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(bytes.len(), 44 + 30);
        assert_eq!(&bytes[40..44], &30u32.to_le_bytes());
        assert_eq!(&bytes[62..66], &[0, 0, 0, 64]);
    }
}
