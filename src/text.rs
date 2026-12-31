//! Préparation du texte : découpage en passages lisibles d'une traite.

use crate::directions::Lead;
use std::ops::Range;

/// En dessous, une phrase est regroupée avec la suivante (« Oui. » seul sonne mal).
const MIN_CHARS: usize = 40;
/// Au-dessus, une phrase est coupée à une virgule ou à une espace.
pub const MAX_CHARS: usize = 280;

const ABBREVIATIONS: &[&str] = &[
    "m", "mm", "mme", "mmes", "mlle", "mlles", "dr", "pr", "me", "st", "ste", "art", "av", "bd",
    "cf", "chap", "env", "ex", "fig", "no", "n°", "p", "pp", "tél", "vol", "mr", "mrs", "ms",
    "prof", "vs",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Segment {
    pub speaker: Option<i32>,
    /// Position en octets dans le texte d'origine.
    pub range: Range<usize>,
    /// Le passage termine un paragraphe : la pause qui suit est plus longue.
    pub ends_paragraph: bool,
    /// Timecode auquel le passage doit commencer, en secondes.
    pub start: Option<f64>,
    /// Fin du créneau, quand elle est indiquée.
    pub end: Option<f64>,
    /// Pause et respiration demandées juste avant.
    pub lead: Lead,
}

pub fn split(text: &str) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive(['\n', '\r']) {
        let first = segments.len();
        for sentence in sentences(line) {
            for piece in cut_long(line, sentence) {
                push(&mut segments, first, text, line_start + piece.start..line_start + piece.end);
            }
        }
        if segments.len() > first {
            segments.last_mut().unwrap().ends_paragraph = true;
        }
        line_start += line.len();
    }
    segments
}

/// Texte réellement envoyé au moteur : sans mise en forme de sous-titres, caractères de contrôle
/// ni espaces multiples.
pub fn clean(raw: &str) -> String {
    let visible: String = without_markup(raw)
        .chars()
        .map(|c| if c.is_control() || c == '\u{feff}' { ' ' } else { c })
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Retire `<i>`, `</font>`, `<v Paul>`, `{\\an8}`… mais garde les balises du moteur (`<laugh>`).
fn without_markup(raw: &str) -> String {
    const TAGS: [&str; 9] = ["i", "b", "u", "s", "c", "v", "font", "ruby", "rt"];
    let mut kept = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find(['<', '{']) {
        kept.push_str(&rest[..open]);
        let tail = &rest[open..];
        let close = if tail.starts_with("{\\") { tail.find("}") } else { tail.find(">") };
        let markup = close.filter(|&close| {
            let name = tail[1..close].trim_start_matches("/");
            let name = name.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
            tail.starts_with("{\\") || (tail.starts_with("<") && TAGS.contains(&name.to_lowercase().as_str()))
        });
        let skip = match markup {
            Some(close) => close + 1,
            None => {
                kept.push_str(&tail[..1]);
                1
            }
        };
        rest = &tail[skip..];
    }
    kept.push_str(rest);
    kept
}

/// Décode un fichier texte : UTF-8, UTF-16 avec BOM, sinon Latin-1.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|b| unit([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    }
}

fn push(segments: &mut Vec<Segment>, first: usize, text: &str, range: Range<usize>) {
    let raw = &text[range.clone()];
    let start = range.start + (raw.len() - raw.trim_start().len());
    let end = start + raw.trim().len();
    if !text[start..end].chars().any(char::is_alphanumeric) {
        return;
    }
    if segments.len() > first {
        let previous = segments.last_mut().unwrap();
        let previous_chars = text[previous.range.clone()].chars().count();
        let merged_chars = text[previous.range.start..end].chars().count();
        if previous_chars < MIN_CHARS && merged_chars <= MAX_CHARS {
            previous.range.end = end;
            return;
        }
    }
    segments.push(Segment { range: start..end, ..Default::default() });
}

fn sentences(line: &str) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|&(_, c)| c);
    let offset = |i: usize| chars.get(i).map_or(line.len(), |&(o, _)| o);

    let mut result = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < chars.len() {
        let c = chars[i].1;
        i += 1;
        let full_width = matches!(c, '。' | '！' | '？');
        if !full_width && !matches!(c, '.' | '!' | '?' | '…' | '।' | '؟') {
            continue;
        }
        let dot = i - 1;
        while matches!(at(i), Some('.' | '!' | '?' | '…' | '。' | '！' | '？')) {
            i += 1;
        }
        let single_dot = c == '.' && i == dot + 1;
        // Guillemet ou parenthèse fermante, éventuellement précédé d'une espace (« … »).
        loop {
            match (at(i), at(i + 1)) {
                (Some('"' | '”' | '’' | '»' | ')' | ']' | '」'), _) => i += 1,
                (Some(space), Some('»')) if space.is_whitespace() => i += 2,
                _ => break,
            }
        }
        let boundary = full_width || at(i).is_none_or(char::is_whitespace);
        if !boundary || (single_dot && is_abbreviation(&line[offset(start)..offset(dot)])) {
            continue;
        }
        // Une minuscule après un point simple ou des points de suspension : la phrase continue.
        let next = chars[i..].iter().map(|&(_, c)| c).find(|c| !c.is_whitespace());
        if matches!(c, '.' | '…') && next.is_some_and(char::is_lowercase) {
            continue;
        }
        result.push(offset(start)..offset(i));
        start = i;
    }
    if start < chars.len() {
        result.push(offset(start)..line.len());
    }
    result
}

fn is_abbreviation(before_dot: &str) -> bool {
    let word = before_dot
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '«' | '"' | '\'' | '’' | '-'))
        .next()
        .unwrap_or("");
    let initial = word.chars().count() == 1 && word.chars().all(char::is_uppercase);
    initial || ABBREVIATIONS.contains(&word.to_lowercase().as_str())
}

fn cut_long(line: &str, sentence: Range<usize>) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = sentence.start;
    loop {
        let rest = &line[start..sentence.end];
        let Some((limit, _)) = rest.char_indices().nth(MAX_CHARS) else {
            pieces.push(start..sentence.end);
            return pieces;
        };
        let window = &rest[..limit];
        let after = |(i, c): (usize, char)| i + c.len_utf8();
        let cut = window
            .char_indices()
            .filter(|&(i, c)| {
                matches!(c, ',' | ';' | ':' | '—' | '、' | '،' | '，')
                    && rest[i + c.len_utf8()..].starts_with(|n: char| n.is_whitespace() || !c.is_ascii())
            })
            .map(after)
            .rfind(|&i| i > limit / 3)
            .or_else(|| window.char_indices().filter(|(_, c)| c.is_whitespace()).map(after).last())
            .unwrap_or(limit);
        pieces.push(start..start + cut);
        start += cut;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &str) -> Vec<&str> {
        split(text).into_iter().map(|s| &text[s.range]).collect()
    }

    #[test]
    fn splits_french_sentences() {
        let text = "Le train de huit heures est encore en retard ce matin. Est-ce que tu viens quand même avec nous ? Oui, bien sûr !";
        assert_eq!(
            parts(text),
            [
                "Le train de huit heures est encore en retard ce matin.",
                "Est-ce que tu viens quand même avec nous ?",
                "Oui, bien sûr !",
            ]
        );
    }

    #[test]
    fn keeps_abbreviations_and_decimals_whole() {
        let text = "M. Durand et le Dr. Petit ont payé 3.14 euros à J. Martin, etc. puis ils sont partis.";
        assert_eq!(parts(text), [text]);
    }

    #[test]
    fn merges_short_sentences_but_not_paragraphs() {
        assert_eq!(parts("Oui. Non. Peut-être."), ["Oui. Non. Peut-être."]);
        let segments = split("Titre\r\n\r\nPremier paragraphe.");
        assert_eq!(segments.len(), 2);
        assert!(segments.iter().all(|s| s.ends_paragraph));
    }

    #[test]
    fn keeps_closing_quote_with_sentence() {
        let text = "« Je ne reviendrai plus jamais dans cette maison ! » Elle claqua la porte.";
        assert_eq!(
            parts(text),
            ["« Je ne reviendrai plus jamais dans cette maison ! »", "Elle claqua la porte."]
        );
    }

    #[test]
    fn cuts_long_text_without_losing_anything() {
        for text in ["un mot, ".repeat(200), "é".repeat(1000), "漢字、".repeat(300)] {
            let segments = split(&text);
            assert!(segments.len() > 1);
            assert!(segments.iter().all(|s| text[s.range.clone()].chars().count() <= MAX_CHARS));
            let kept: String = segments.iter().map(|s| &text[s.range.clone()]).collect();
            let strip = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            assert_eq!(strip(&kept), strip(&text));
        }
    }

    #[test]
    fn ignores_text_without_words() {
        assert!(split("").is_empty());
        assert!(split(" \n ... \n— !\n").is_empty());
    }

    #[test]
    fn decodes_common_encodings() {
        for bytes in [&b"\xc3\xa9t\xc3\xa9"[..], b"\xef\xbb\xbf\xc3\xa9t\xc3\xa9", b"\xe9t\xe9", b"\xff\xfe\xe9\0t\0\xe9\0"] {
            assert_eq!(decode(bytes), "été");
        }
    }

    #[test]
    fn clean_removes_subtitle_markup_only() {
        assert_eq!(clean("{\\an8}<i>Bon</i> <font color=\"red\">jour</font>"), "Bon jour");
        assert_eq!(clean("a < b <laugh> {x} <v Paul>oui"), "a < b <laugh> {x} oui");
    }

    #[test]
    fn clean_removes_control_characters() {
        assert_eq!(clean("a\0b\t c\u{feff}\n d"), "a b c d");
    }
}
