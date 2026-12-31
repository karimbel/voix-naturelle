#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod ambience;
mod avatars;
mod directions;
mod engine;
mod sound;
mod text;
mod theme;
mod timecode;
mod wallpaper;

use eframe::egui;
use engine::{Synthesizer, Voice, WavWriter};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("--synth") => synth_file(&args[1..]),
        _ => run_app(args.first()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run_app(file: Option<&String>) -> Result<(), String> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{} v{}", app::TITLE, env!("CARGO_PKG_VERSION")))
            .with_inner_size([1080.0, 780.0])
            .with_min_inner_size([720.0, 520.0])
            .with_icon(theme::icon()),
        ..Default::default()
    };
    let file = file.cloned();
    let result = eframe::run_native(
        "voix-naturelle",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, file.as_deref().map(Path::new))))),
    );
    result.map_err(|error| {
        let message = format!("L'interface n'a pas pu démarrer : {error}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(app::TITLE)
            .set_description(&message)
            .show();
        message
    })
}

/// `--synth texte.txt sortie.wav [voix] [langue] [vitesse]`
fn synth_file(args: &[String]) -> Result<(), String> {
    let [input, output, rest @ ..] = args else {
        return Err("Usage : voix-naturelle --synth texte.txt sortie.wav [F1…M5] [langue] [vitesse]".into());
    };
    let option = |i: usize, default: &'static str| rest.get(i).map_or(default, String::as_str);
    let voice = Voice {
        speaker: app::voice_by_name(option(0, "F1")).ok_or("Voix inconnue (F1 à F5, M1 à M5).")?,
        lang: app::lang_by_code(option(1, "fr")).ok_or("Langue inconnue.")?,
        speed: option(2, "1")
            .parse()
            .ok()
            .filter(|speed| (0.5..=2.0).contains(speed))
            .ok_or("Vitesse invalide (0.5 à 2).")?,
        steps: app::DEFAULT_STEPS,
    };
    let bytes = std::fs::read(input).map_err(|e| format!("{input} : {e}"))?;
    let source = text::decode(&bytes);
    let segments = timecode::segments(&source);
    if segments.is_empty() {
        return Err("Le fichier ne contient aucun texte à lire.".into());
    }
    let mut synth = Synthesizer::load()?;
    let started = std::time::Instant::now();
    let sample_rate = synth.sample_rate;
    let file_error = |e| format!("{output} : {e}");
    let mut wav = WavWriter::create(output.into(), sample_rate).map_err(file_error)?;
    let mut written = Ok(());
    let (mut index, mut clock) = (0, 0);
    let origin = timecode::base(&segments);
    synth.narrate(&source, &segments, voice, origin, |passage| {
        let begin = origin + (clock + passage.before) as f64 / f64::from(sample_rate);
        clock += passage.before + passage.samples.len();
        if passage.too_long {
            let wanted = segments[..=index].iter().rev().find_map(|s| s.start).map(timecode::format).unwrap_or_default();
            println!("Trop long pour son créneau : passage {} ({wanted}), lu à {begin:.2} s", index + 1);
        }
        index += 1;
        written = wav.write(&passage);
        written.is_ok()
    })?;
    written.and_then(|()| wav.finish()).map_err(file_error)?;
    println!(
        "{} passages, {:.1} s d'audio en {:.1} s",
        segments.len(),
        clock as f32 / sample_rate as f32,
        started.elapsed().as_secs_f32()
    );
    Ok(())
}
