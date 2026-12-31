//! Interactions des badges. La sélection reste celle de TextEdit (copie, clavier, annulation).
use super::*;
use egui::text::{CCursorRange, CharIndex};

fn ranges(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let (mut byte, mut chars) = (0, 0);
    directions::find(text).into_iter().filter_map(move |d| {
        let tag = &text[d.range.clone()];
        if badge_kind(&d, text).is_none() {
            return None;
        }
        let start = chars + text[byte..d.range.start].chars().count();
        chars = start + tag.chars().count();
        byte = d.range.end;
        Some(start..chars)
    })
}

fn selection(range: Range<usize>) -> CCursorRange {
    CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end))
}

// Réutiliser les positions réelles des glyphes, y compris après un retour à la ligne.
fn hit(galley: &egui::Galley, pos: egui::Pos2) -> Option<Range<usize>> {
    let mut first = 0;
    for row in &galley.rows {
        let end = first + row.glyphs.len();
        if !row.glyphs.is_empty() && row.rect().y_range().contains(pos.y) {
            for range in ranges(&galley.job.text) {
                if range.start >= end {
                    break;
                }
                if range.end <= first {
                    continue;
                }
                let left = range.start.saturating_sub(first);
                let right = range.end.min(end) - first;
                let rect = row.glyphs[left]
                    .font_rect()
                    .union(row.glyphs[right - 1].font_rect())
                    .translate(row.pos.to_vec2())
                    .expand2(vec2(7., 1.));
                if rect.contains(pos) {
                    return Some(range);
                }
            }
            break;
        }
        first += row.char_count_including_newline().0;
    }
    None
}

pub(super) fn interact(ui: &Ui, output: &egui::text_edit::TextEditOutput) {
    let r = &output.response;
    let Some(pos) = r.hover_pos() else { return };
    if !output.text_clip_rect.contains(pos) || ui.input(|i| !i.modifiers.is_none()) {
        return;
    }
    let Some(range) = hit(&output.galley, (pos - output.galley_pos).to_pos2()) else { return };
    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    egui::Response::clone(r).on_hover_text("Clic pour sélectionner · Suppr pour retirer · Double-clic pour modifier");
    if r.clicked() && !r.double_clicked() && !r.triple_clicked() {
        let mut state = output.state.clone();
        state.cursor.set_char_range(Some(selection(range)));
        state.store(ui.ctx(), r.id);
        r.request_focus();
        ui.ctx().request_repaint();
    }
}

// Retirer seulement l’espace devenu superflu. Préserver les sauts de ligne et la ponctuation.
fn deletion(text: &str, mut range: Range<usize>) -> Range<usize> {
    let mut chars = text.chars();
    let before = range.start.checked_sub(1).and_then(|i| chars.nth(i));
    let after = chars.nth(range.len());
    if after == Some(' ') && matches!(before, None | Some(' ' | '\n')) {
        range.end += 1;
    } else if before == Some(' ') && matches!(after, None | Some('\n' | '.' | ',')) {
        range.start -= 1;
    }
    range
}

pub(super) fn prepare_delete(ui: &Ui, id: egui::Id, text: &str) -> Option<Range<usize>> {
    let mut state = TextEdit::load_state(ui.ctx(), id)?;
    let cursor = state.cursor.char_range()?.as_sorted_char_range();
    let current = cursor.start.0..cursor.end.0;
    let (back, forward) = ui.input(|i| (i.key_pressed(Key::Backspace), i.key_pressed(Key::Delete)));
    let deleting = (back || forward) && ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.modifiers.is_none());
    if current.is_empty() && !deleting {
        return None;
    }
    let range = ranges(text).find(|r| {
        *r == current
            || (current.is_empty() && ((back && r.end == current.start) || (forward && r.start == current.start)))
    })?;
    if deleting {
        state.cursor.set_char_range(Some(selection(deletion(text, range))));
        state.store(ui.ctx(), id);
        return None;
    }
    Some(range)
}

pub(super) fn remove(ui: &Ui, id: egui::Id, text: &mut String, range: Range<usize>) {
    let range = deletion(text, range);
    text.delete_char_range(CharIndex(range.start)..CharIndex(range.end));
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(range.start))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}
