//! Scripts de voix off : un timecode en début de ligne, des indications entre crochets, le texte.
//!
//! ```text
//! 00:05   [Toits de Lyon • À voix basse.]
//! Cinq heures du matin. Vous dormez encore ?
//! ```
//!
//! Les indications sont traitées par le module `directions`.
//!
//! C'est la seule écriture proposée à l'utilisateur ; un fichier SRT ou VTT y est converti à
//! l'ouverture. Les autres formes courantes restent comprises dans un texte collé : `[00:12]`,
//! `1:02:03`, `00:00:12:05`, blocs SRT.

use crate::directions::{self, Lead};
use crate::text::{self, MAX_CHARS, Segment};
use std::ops::Range;

/// Cadence supposée quand le timecode compte les images (HH:MM:SS:II).
const FRAMES_PER_SECOND: f64 = 25.0;

struct Cue {
    start: f64,
    end: Option<f64>,
    /// Début de la ligne du timecode, où peuvent déjà se trouver des indications.
    line: usize,
    range: Range<usize>,
}

struct Timing<'a> {
    start: f64,
    end: Option<f64>,
    /// Texte qui suit le repère sur la même ligne.
    rest: &'a str,
    subtitle: bool,
}

/// Découpe le texte en passages, calés sur ses timecodes s'il en contient.
pub fn segments(text: &str) -> Vec<Segment> {
    let mut parts = split_script(text);
    let voices: Vec<_> = directions::find(text).into_iter().filter_map(|d| {
        Some((d.range.end, directions::speaker(&text[d.range])?))
    }).collect();
    for part in &mut parts {
        let n = voices.partition_point(|(end, _)| *end <= part.range.start);
        if n > 0 {
            part.speaker = Some(voices[n - 1].1);
        }
    }
    parts
}

fn split_script(text: &str) -> Vec<Segment> {
    // Un passage commence à chaque pause ou respiration.
    let leads: Vec<(usize, Lead)> =
        directions::find(text).into_iter().filter_map(|d| {
            let lead = d.lead.or_else(|| directions::speaker(&text[d.range.clone()]).map(|_| Lead::default()))?;
            Some((d.range.start, lead))
        }).collect();
    let text = &directions::blank(text);
    let subtitles = text.lines().filter_map(timing).any(|t| t.subtitle);
    let mut cues = cues(text);
    if cues.is_empty() {
        return split_at_leads(text, 0, 0..text.len(), &leads, text::split);
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut segments = Vec::new();
    for cue in cues {
        // Un sous-titre se lit d'une traite ; ailleurs, on suit les phrases et les paragraphes.
        let split = |raw: &str| {
            if subtitles && text::clean(raw).chars().count() <= MAX_CHARS {
                let start = raw.len() - raw.trim_start().len();
                vec![Segment { range: start..start + raw.trim().len(), ..Default::default() }]
            } else {
                text::split(raw)
            }
        };
        let mut parts = split_at_leads(text, cue.line, cue.range, &leads, split);
        if let Some(first) = parts.first_mut() {
            first.start = Some(cue.start);
        }
        if let Some(last) = parts.last_mut() {
            last.end = cue.end;
        }
        segments.append(&mut parts);
    }
    segments
}

/// Découpe une partie du texte, en coupant aussi à chaque pause ou respiration trouvée depuis `line`.
fn split_at_leads(
    text: &str,
    line: usize,
    range: Range<usize>,
    leads: &[(usize, Lead)],
    split: impl Fn(&str) -> Vec<Segment>,
) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut pending = Lead::default();
    let mut from = range.start;
    let inside = leads.iter().copied().filter(|(at, _)| (line..range.end).contains(at));
    for (to, next) in inside.chain([(range.end, Lead::default())]) {
        let to = to.max(from);
        for mut part in split(&text[from..to]) {
            part.range = part.range.start + from..part.range.end + from;
            if text::clean(&text[part.range.clone()]).chars().any(char::is_alphanumeric) {
                part.lead = std::mem::take(&mut pending);
                segments.push(part);
            }
        }
        pending.add(next);
        from = to;
    }
    segments
}

fn cues(text: &str) -> Vec<Cue> {
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        lines.push((offset, line, timing(line)));
        offset += line.len();
    }
    let subtitles = lines.iter().any(|(_, _, t)| t.as_ref().is_some_and(|t| t.subtitle));

    let mut cues: Vec<Cue> = Vec::new();
    // Un titre placé avant le premier repère est lu au début.
    let mut open = !subtitles;
    if open && let Some(first) = lines.iter().find_map(|(_, _, t)| t.as_ref()) {
        cues.push(Cue { start: whole_hours(first.start), end: None, line: 0, range: 0..0 });
    }
    for (i, (offset, line, timing)) in lines.iter().enumerate() {
        let line_end = offset + line.len();
        match timing {
            Some(t) if t.subtitle == subtitles => {
                let start = if t.subtitle { line_end } else { line_end - t.rest.len() };
                cues.push(Cue { start: t.start, end: t.end, line: *offset, range: start..line_end });
                open = true;
            }
            _ if subtitles && line.trim().is_empty() => open = false,
            // Numéro du sous-titre suivant, quand la ligne vide manque.
            _ if subtitles
                && line.trim().chars().all(|c| c.is_ascii_digit())
                && lines.get(i + 1).is_some_and(|(_, _, t)| t.is_some()) =>
            {
                open = false;
            }
            _ if open => {
                if let Some(cue) = cues.last_mut() {
                    cue.range.end = line_end;
                }
            }
            _ => {}
        }
    }
    cues
}

fn timing(line: &str) -> Option<Timing<'_>> {
    let trimmed = line.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (inner, closing) = match trimmed.chars().next()? {
        '[' => (&trimmed[1..], Some(']')),
        '(' => (&trimmed[1..], Some(')')),
        _ => (trimmed, None),
    };
    let (start, after) = time(inner.trim_start())?;
    let mut rest = after;
    let mut end = None;
    let mut arrow = false;
    let separated = after.trim_start();
    for separator in ["-->", "→", "-", "–", "—"] {
        if let Some(tail) = separated.strip_prefix(separator)
            && let Some((time, tail)) = time(tail.trim_start())
        {
            end = Some(time).filter(|end| *end > start);
            rest = tail;
            arrow = separator == "-->";
            break;
        }
    }
    let subtitle = arrow && closing.is_none();
    match closing {
        Some(bracket) => rest = rest.trim_start().strip_prefix(bracket)?,
        // « 0:05Texte » ou « 3:16, dit-il » ne sont pas des repères.
        None if !rest.is_empty() && !rest.starts_with(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | '|')) => {
            return None;
        }
        None => {}
    }
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':' | '|'));
    Some(Timing { start, end, rest, subtitle })
}

/// Lit `m:s`, `h:m:s` ou `h:m:s:images`, avec millièmes éventuels.
/// Renvoie les secondes et la suite du texte.
pub fn time(s: &str) -> Option<(f64, &str)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut groups: Vec<u32> = Vec::new();
    let mut rest = s;
    loop {
        let n = digits(rest);
        if !(1..=3).contains(&n) || (!groups.is_empty() && n != 2) {
            return None;
        }
        groups.push(rest[..n].parse().ok()?);
        rest = &rest[n..];
        let separator = rest.starts_with(':') || (groups.len() == 3 && rest.starts_with(';'));
        if groups.len() == 4 || !separator || digits(&rest[1..]) == 0 {
            break;
        }
        rest = &rest[1..];
    }
    let (hours, minutes, seconds, frames) = match groups[..] {
        [m, s] => (0, m, s, 0),
        [h, m, s] => (h, m, s, 0),
        [h, m, s, f] => (h, m, s, f),
        _ => return None,
    };
    if seconds > 59 || (groups.len() > 2 && minutes > 59) {
        return None;
    }
    let mut total = f64::from(hours * 3600 + minutes * 60 + seconds) + f64::from(frames) / FRAMES_PER_SECOND;
    if groups.len() < 4 && let Some(tail) = rest.strip_prefix(['.', ',']) {
        let n = digits(tail);
        if (1..=3).contains(&n) {
            total += f64::from(tail[..n].parse::<u32>().ok()?) / 10f64.powi(n as i32);
            rest = &tail[n..];
        }
    }
    Some((total, rest))
}

/// Les montages commencent souvent à 01:00:00:00 : les heures pleines qui précèdent le premier
/// passage ne sont pas du silence à lire.
pub fn base(segments: &[Segment]) -> f64 {
    whole_hours(segments.first().and_then(|s| s.start).unwrap_or(0.0))
}

fn whole_hours(seconds: f64) -> f64 {
    (seconds / 3600.0).floor() * 3600.0
}

/// Réécrit des sous-titres SRT ou VTT en lignes « 00:05 texte », comptées depuis le début du montage.
pub fn simplify(text: &str) -> Option<String> {
    let text = &directions::blank(text);
    if !text.lines().filter_map(timing).any(|t| t.subtitle) {
        return None;
    }
    let mut cues = cues(text);
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    let base = whole_hours(cues.first()?.start);
    let lines = cues.iter().filter_map(|cue| {
        let words = text::clean(&text[cue.range.clone()]);
        words.chars().any(char::is_alphanumeric).then(|| {
            let tenths = ((cue.start - base) * 10.0).round() as u64;
            let decimal = if tenths % 10 > 0 { format!(",{}", tenths % 10) } else { String::new() };
            format!("{}{decimal} {words}\n", format((tenths / 10) as f64))
        })
    });
    Some(lines.collect())
}

/// `00:05`, `12:30` ou `1:02:03`.
pub fn format(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s / 3600 {
        0 => format!("{:02}:{:02}", s / 60, s % 60),
        hours => format!("{hours}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<(Option<f64>, Option<f64>, String)> {
        segments(text).into_iter().map(|s| (s.start, s.end, text::clean(&text[s.range]))).collect()
    }

    #[test]
    fn reads_srt() {
        let srt = "1\r\n00:00:01,500 --> 00:00:04,000\r\n<i>Bonjour</i> à tous,\r\nbienvenue.\r\n\r\n2\r\n00:00:05,000 --> 00:00:07,250\r\nEn 2024\r\n3\r\n00:01:00,000 --> 00:01:02,000\r\n1984\r\n\r\n4\r\n00:01:05,000 --> 00:01:06,000\r\n♪♪\r\n";
        assert_eq!(
            read(srt),
            [
                (Some(1.5), Some(4.0), "Bonjour à tous, bienvenue.".into()),
                (Some(5.0), Some(7.25), "En 2024".into()),
                (Some(60.0), Some(62.0), "1984".into()),
            ]
        );
    }

    #[test]
    fn reads_the_simple_form() {
        assert_eq!(
            read("0:05 Bonjour.\n0:12,5 La suite.\n1:02:03 Fin."),
            [
                (Some(5.0), None, "Bonjour.".into()),
                (Some(12.5), None, "La suite.".into()),
                (Some(3723.0), None, "Fin.".into()),
            ]
        );
    }

    #[test]
    fn reads_a_script_without_its_directions() {
        let text = "00:00   [Toits de Lyon • Démarrer à voix basse, accélérer sur les trois sons.]\nCinq heures du matin. Vous dormez encore ? Écoutez. Un moteur démarre.\n\n00:20 [Marché]\nBonjour [sourire] à tous.";
        let found = read(text);
        assert_eq!(found[0], (Some(0.0), None, "Cinq heures du matin. Vous dormez encore ?".into()));
        assert_eq!(found[1], (None, None, "Écoutez. Un moteur démarre.".into()));
        // Le texte d'origine garde l'indication ; le moteur, lui, lit `directions::blank`.
        assert_eq!(found[2], (Some(20.0), None, "Bonjour [sourire] à tous.".into()));
    }

    #[test]
    fn splits_at_pauses_and_breaths() {
        let text = "00:05 [Marché • pause 2 s]\nOui. [pause] Non. [respiration]\n[pause 1 s] Peut-être. [pause]\n00:20 Fin.";
        let found: Vec<_> = segments(text).into_iter().map(|s| (&text[s.range], s.start, s.lead)).collect();
        let lead = |pause, breath| Lead { pause, breath };
        assert_eq!(
            found,
            [
                ("Oui.", Some(5.0), lead(Some(2.0), false)),
                ("Non.", None, lead(Some(1.0), false)),
                ("Peut-être.", None, lead(Some(1.0), true)),
                ("Fin.", Some(20.0), lead(None, false)),
            ]
        );
        assert_eq!(segments("Un. [pause 3 s] Deux.")[1].lead.pause, Some(3.0));
    }

    #[test]
    fn simplifies_subtitles() {
        let srt = "1\n01:00:01,480 --> 01:00:04,000\n<i>Bonjour</i>\nà tous.\n\n2\n01:01:04,960 --> 01:01:07,000\n- Merci !\n\n3\n01:02:00,000 --> 01:02:01,000\n♪\n";
        let simple = simplify(srt).unwrap();
        assert_eq!(simple, "00:01,5 Bonjour à tous.\n01:05 - Merci !\n");
        assert_eq!(read(&simple).len(), 2);
        assert_eq!(simplify("0:05 Bonjour."), None);
    }

    #[test]
    fn reads_vtt() {
        let vtt = "WEBVTT\n\nNOTE auteur\n\nintro\n00:01.000 --> 00:02.500 align:start\nSalut.\n";
        assert_eq!(read(vtt), [(Some(1.0), Some(2.5), "Salut.".into())]);
    }

    #[test]
    fn reads_timecodes_at_line_start() {
        let text = "Mon film\n[00:05] Une porte s'ouvre.\nElle entre.\n(1:02:03 - 1:02:06) Fin.\n01:02:10:05 - Générique";
        assert_eq!(
            read(text),
            [
                (Some(0.0), None, "Mon film".into()),
                (Some(5.0), None, "Une porte s'ouvre.".into()),
                (None, None, "Elle entre.".into()),
                (Some(3723.0), Some(3726.0), "Fin.".into()),
                (Some(3730.2), None, "Générique".into()),
            ]
        );
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        for text in ["À 12:30, déjeuner avec Paul", "3:16, dit-il", "12h30 Déjeuner", "[1] Une note", "Le train de 08:45:10 part.", "3:2 pour nous", "[00:75] non"] {
            assert!(segments(text).iter().all(|s| s.start.is_none()), "{text}");
        }
    }

    #[test]
    fn only_first_part_of_a_long_cue_is_timed() {
        let text = format!("[00:10] {}\n[02:00] Fin.", "Une phrase assez longue pour compter vraiment. ".repeat(12));
        let found = segments(&text);
        assert!(found.len() > 3);
        assert_eq!(found.iter().filter_map(|s| s.start).collect::<Vec<_>>(), [10.0, 120.0]);
        assert_eq!(found[0].start, Some(10.0));
    }

    #[test]
    fn skips_whole_hours_before_first_cue() {
        assert_eq!(base(&segments("01:00:04:00 Début")), 3600.0);
        assert_eq!(base(&segments("Titre\n01:00:04:00 Début")), 3600.0);
        assert_eq!(base(&segments("[59:59] Presque")), 0.0);
        assert_eq!(base(&segments("Sans repère")), 0.0);
    }
}

#[test]
fn dialogue_keeps_voices_across_pauses_and_cues() {
    let script = "00:00 [voix Léa] Salut ! [pause 1 s] Tu viens ?\n00:03 [voix Hugo] Oui. [voix M5] Moi aussi !";
    let parts = segments(script);
    assert_eq!(parts.iter().map(|s| s.speaker).collect::<Vec<_>>(), [Some(0), Some(0), Some(5), Some(9)]);
    assert_eq!(parts[1].lead.pause, Some(1.));
    assert_eq!(parts[2].start, Some(3.));
    assert_eq!(&script[parts[3].range.clone()], "Moi aussi !");
    assert_eq!(segments("[voix inconnue] Bonjour.")[0].speaker, None);
}
