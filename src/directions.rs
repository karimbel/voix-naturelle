//! Indications de jeu écrites entre crochets : `[Toits de Lyon • voix basse]`, `[pause 2 s]`.
//!
//! Aucune n'est lue. Les pauses et les respirations sont jouées à l'endroit où elles sont écrites.

use crate::timecode;
use std::ops::Range;

const DEFAULT_PAUSE: f64 = 1.0;
const SHORT_PAUSE: f64 = 0.5;
const LONG_PAUSE: f64 = 2.0;
const MAX_PAUSE: f64 = 60.0;

/// Ce qui précède un passage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lead {
    /// Silence demandé, en secondes.
    pub pause: Option<f64>,
    pub breath: bool,
}

impl Lead {
    pub fn add(&mut self, other: Lead) {
        if let Some(pause) = other.pause {
            self.pause = Some(self.pause.unwrap_or(0.0) + pause);
        }
        self.breath |= other.breath;
    }
}

pub struct Direction {
    pub range: Range<usize>,
    /// Vide si l'indication n'a pas d'effet sur la voix.
    pub lead: Option<Lead>,
}

/// Une indication peut tenir sur plusieurs lignes, mais pas enjamber une ligne vide : un crochet
/// oublié ne fait pas taire la suite. `[00:12]` est un timecode, pas une indication.
pub fn find(text: &str) -> Vec<Direction> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = text[from..].find('[').map(|i| from + i) {
        from = open + 1;
        let Some(close) = text[from..].find(']').map(|i| from + i) else { break };
        let inner = &text[from..close];
        let blank_line = inner.split('\n').skip(1).any(|line| line.trim().is_empty());
        if blank_line || inner.contains('[') || timecode::time(inner.trim_start()).is_some() {
            continue;
        }
        found.push(Direction { range: open..close + 1, lead: lead(inner) });
        from = close + 1;
    }
    found
}

/// Remplace les indications par des espaces, sans déplacer le reste du texte.
pub fn blank(text: &str) -> String {
    let mut spoken = String::with_capacity(text.len());
    let mut from = 0;
    for Direction { range, .. } in find(text) {
        spoken.push_str(&text[from..range.start]);
        spoken.extend(text[range.clone()].bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
        from = range.end;
    }
    spoken.push_str(&text[from..]);
    spoken
}

pub fn speaker(tag: &str) -> Option<i32> {
    let name = tag.strip_prefix("[voix ")?.strip_suffix(']')?.trim();
    crate::avatars::NAMES.iter().position(|n| n.to_lowercase() == name.to_lowercase())
        .map(|i| i as i32).or_else(|| crate::app::voice_by_name(name))
}

fn lead(inner: &str) -> Option<Lead> {
    let mut lead = Lead::default();
    for item in inner.replace(", ", "•").split(['•', ';', '|', '/', '+', '\n']) {
        if let Some(found) = instruction(item) {
            lead.add(found);
        }
    }
    (lead != Lead::default()).then_some(lead)
}

/// Ne reconnaît que les consignes sans ambiguïté : « longue pause », « pause 1,5 s », « respirer ».
/// Un mot inconnu (« sans pause », « pause avant les sons ») et la consigne reste une simple note.
fn instruction(item: &str) -> Option<Lead> {
    let item = item.to_lowercase().replace(['\'', '’'], " ");
    let (mut pause, mut breath, mut seconds) = (false, false, None);
    let mut words = item.trim().trim_end_matches('.').split_whitespace().peekable();
    while let Some(word) = words.next() {
        match word {
            "pause" | "silence" | "temps" => pause = true,
            "respiration" | "respire" | "respirer" | "respirez" | "souffle" | "souffler" | "inspiration"
            | "inspire" | "inspirer" => breath = true,
            "court" | "courte" | "petit" | "petite" | "bref" | "brève" | "léger" | "légère" => {
                seconds = Some(SHORT_PAUSE);
            }
            "long" | "longue" | "grand" | "grande" => seconds = Some(LONG_PAUSE),
            "un" | "une" | "de" | "d" | "et" | "puis" | "son" | "marquer" | "faire" | "prendre" | "reprendre"
            | "laisser" => {}
            _ => {
                let digits = word.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.')).unwrap_or(word.len());
                let value: f64 = word[..digits].replace(',', ".").parse().ok()?;
                let unit = match &word[digits..] {
                    "" => words.next_if(|w| unit_seconds(w).is_some()).unwrap_or("s"),
                    unit => unit,
                };
                seconds = Some(value * unit_seconds(unit)?);
            }
        }
    }
    if !pause && !breath {
        return None;
    }
    let pause = pause.then(|| seconds.unwrap_or(DEFAULT_PAUSE).min(MAX_PAUSE));
    Some(Lead { pause, breath })
}

fn unit_seconds(word: &str) -> Option<f64> {
    match word {
        "s" | "sec" | "seconde" | "secondes" => Some(1.0),
        "ms" => Some(0.001),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_pauses_and_breaths() {
        let pause = |seconds| Some(Lead { pause: Some(seconds), breath: false });
        let breath = Some(Lead { pause: None, breath: true });
        for (inner, expected) in [
            ("pause", pause(1.0)),
            ("Pause 2 s", pause(2.0)),
            ("pause 1,5s", pause(1.5)),
            ("Longue pause.", pause(2.0)),
            ("un temps", pause(1.0)),
            ("3 secondes de silence", pause(3.0)),
            ("pause 400 ms", pause(0.4)),
            ("Respiration", breath),
            ("Reprendre son souffle", breath),
            ("Toits de Lyon • voix basse, pause 2 s, respirer", Some(Lead { pause: Some(2.0), breath: true })),
        ] {
            assert_eq!(lead(inner), expected, "{inner}");
        }
    }

    #[test]
    fn leaves_other_directions_as_notes() {
        for inner in [
            "Toits de Lyon • Démarrer à voix basse, accélérer sur les trois sons.",
            "sans pause",
            "pause avant les trois sons",
            "2 s",
            "le temps passe",
            "",
        ] {
            assert_eq!(lead(inner), None, "{inner}");
        }
    }

    #[test]
    fn blanks_directions_in_place() {
        let text = "[00:12] Oui [é]\n[oubli\n\nsuite] fin";
        assert_eq!(blank(text), "[00:12] Oui     \n[oubli\n\nsuite] fin");
        assert_eq!(blank(text).len(), text.len());
    }
}
