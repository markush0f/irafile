//! Lightweight UTF-8 text input with caret, selection, and word navigation.
use gpui::{prelude::*, *};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInput {
    text: String,
    cursor: usize,
    anchor: usize,
}

impl TextInput {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, value: impl Into<String>, select_all: bool) {
        self.text = value.into();
        self.cursor = self.text.len();
        self.anchor = if select_all { 0 } else { self.cursor };
    }

    pub fn set_with_selection(&mut self, value: impl Into<String>, range: Range<usize>) {
        self.text = value.into();
        let len = self.text.len();
        self.anchor = clamp_boundary(&self.text, range.start.min(len));
        self.cursor = clamp_boundary(&self.text, range.end.min(len));
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    pub fn insert(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() && self.cursor == self.anchor {
            return;
        }
        let range = self.selection();
        self.text.replace_range(range.clone(), &clean);
        self.cursor = range.start + clean.len();
        self.anchor = self.cursor;
    }

    pub fn delete_backward(&mut self, word: bool) {
        let range = self.selection();
        if !range.is_empty() {
            self.text.replace_range(range.clone(), "");
            self.cursor = range.start;
            self.anchor = self.cursor;
            return;
        }
        if self.cursor == 0 {
            return;
        }
        let target = if word {
            prev_word(&self.text, self.cursor)
        } else {
            prev_char(&self.text, self.cursor)
        };
        self.text.replace_range(target..self.cursor, "");
        self.cursor = target;
        self.anchor = self.cursor;
    }

    pub fn delete_forward(&mut self, word: bool) {
        let range = self.selection();
        if !range.is_empty() {
            self.text.replace_range(range.clone(), "");
            self.cursor = range.start;
            self.anchor = self.cursor;
            return;
        }
        if self.cursor >= self.text.len() {
            return;
        }
        let target = if word {
            next_word(&self.text, self.cursor)
        } else {
            next_char(&self.text, self.cursor)
        };
        self.text.replace_range(self.cursor..target, "");
        self.anchor = self.cursor;
    }

    pub fn move_left(&mut self, word: bool, select: bool) {
        if !select && self.cursor != self.anchor {
            self.cursor = self.selection().start;
            self.anchor = self.cursor;
            return;
        }
        self.cursor = if word {
            prev_word(&self.text, self.cursor)
        } else {
            prev_char(&self.text, self.cursor)
        };
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn move_right(&mut self, word: bool, select: bool) {
        if !select && self.cursor != self.anchor {
            self.cursor = self.selection().end;
            self.anchor = self.cursor;
            return;
        }
        self.cursor = if word {
            next_word(&self.text, self.cursor)
        } else {
            next_char(&self.text, self.cursor)
        };
        if !select {
            self.anchor = self.cursor;
        }
    }

    pub fn move_home(&mut self, select: bool) {
        self.cursor = 0;
        if !select {
            self.anchor = 0;
        }
    }

    pub fn move_end(&mut self, select: bool) {
        self.cursor = self.text.len();
        if !select {
            self.anchor = self.cursor;
        }
    }

    /// Handle standard editing keys. Returns true when text content changed.
    pub fn handle_key(
        &mut self,
        key: &Keystroke,
        clipboard: Option<String>,
    ) -> (bool, Option<String>) {
        let ctrl = key.modifiers.control;
        let alt = key.modifiers.alt;
        let shift = key.modifiers.shift;
        match key.key.as_str() {
            "a" if ctrl => {
                self.select_all();
                (false, None)
            }
            "c" if ctrl => {
                let s = self.selected_text();
                let copied = if s.is_empty() {
                    self.text.clone()
                } else {
                    s.to_owned()
                };
                (false, Some(copied))
            }
            "x" if ctrl => {
                let s = self.selected_text().to_owned();
                if s.is_empty() {
                    return (false, None);
                }
                self.delete_backward(false);
                (true, Some(s))
            }
            "v" if ctrl => {
                if let Some(clip) = clipboard {
                    self.insert(&clip);
                    return (true, None);
                }
                (false, None)
            }
            "left" if !alt => {
                self.move_left(ctrl, shift);
                (false, None)
            }
            "right" if !alt => {
                self.move_right(ctrl, shift);
                (false, None)
            }
            "home" => {
                self.move_home(shift);
                (false, None)
            }
            "end" => {
                self.move_end(shift);
                (false, None)
            }
            "backspace" => {
                let before = self.text.len();
                self.delete_backward(ctrl);
                (self.text.len() != before, None)
            }
            "delete" => {
                let before = self.text.len();
                self.delete_forward(ctrl);
                (self.text.len() != before, None)
            }
            "space" if !ctrl && !alt => {
                self.insert(" ");
                (true, None)
            }
            _ if !ctrl && !alt => {
                if let Some(ch) = &key.key_char {
                    let before = self.text.clone();
                    self.insert(ch);
                    return (self.text != before, None);
                }
                (false, None)
            }
            _ => (false, None),
        }
    }

    pub fn render(&self, placeholder: &str, ink: u32, muted: u32, sel_bg: u32) -> Div {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .min_w_0()
            .overflow_hidden();
        if self.text.is_empty() {
            return row
                .child(div().w(px(1.)).h(px(15.)).bg(rgb(ink)).flex_shrink_0())
                .child(
                    div()
                        .ml(px(2.))
                        .text_color(rgb(muted))
                        .truncate()
                        .child(placeholder.to_owned()),
                );
        }
        let range = self.selection();
        if !range.is_empty() {
            let before = self.text[..range.start].to_owned();
            let selected = self.text[range.clone()].to_owned();
            let after = self.text[range.end..].to_owned();
            if !before.is_empty() {
                row = row.child(div().text_color(rgb(ink)).child(before));
            }
            row = row.child(div().bg(rgb(sel_bg)).text_color(rgb(ink)).child(selected));
            if !after.is_empty() {
                row = row.child(div().text_color(rgb(ink)).child(after));
            }
            return row;
        }
        let before = self.text[..self.cursor].to_owned();
        let after = self.text[self.cursor..].to_owned();
        if !before.is_empty() {
            row = row.child(div().text_color(rgb(ink)).child(before));
        }
        row = row.child(div().w(px(1.)).h(px(15.)).bg(rgb(ink)).flex_shrink_0());
        if !after.is_empty() {
            row = row.child(div().text_color(rgb(ink)).child(after));
        }
        row
    }
}

fn clamp_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn prev_char(s: &str, idx: usize) -> usize {
    s[..idx].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char(s: &str, idx: usize) -> usize {
    s[idx..]
        .chars()
        .next()
        .map_or(s.len(), |c| idx + c.len_utf8())
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn prev_word(s: &str, mut idx: usize) -> usize {
    while idx > 0 {
        let prev = prev_char(s, idx);
        let c = s[prev..idx].chars().next().unwrap();
        idx = prev;
        if is_word(c) {
            break;
        }
    }
    while idx > 0 {
        let prev = prev_char(s, idx);
        let c = s[prev..idx].chars().next().unwrap();
        if !is_word(c) {
            break;
        }
        idx = prev;
    }
    idx
}

fn next_word(s: &str, mut idx: usize) -> usize {
    while idx < s.len() {
        let c = s[idx..].chars().next().unwrap();
        if !is_word(c) {
            break;
        }
        idx += c.len_utf8();
    }
    while idx < s.len() {
        let c = s[idx..].chars().next().unwrap();
        if is_word(c) {
            break;
        }
        idx += c.len_utf8();
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::TextInput;

    #[test]
    fn caret_selection_and_word_edits_preserve_utf8() {
        let mut input = TextInput::default();
        input.set("hola niño_1.txt", false);
        input.move_left(true, false);
        assert_eq!(input.selection(), 13..13);
        input.move_left(true, true);
        assert_eq!(input.selected_text(), "niño_1.");
        input.insert("archivo.");
        assert_eq!(input.as_str(), "hola archivo.txt");
        input.move_home(false);
        input.delete_forward(true);
        assert_eq!(input.as_str(), "archivo.txt");
        input.select_all();
        input.delete_backward(false);
        assert!(input.as_str().is_empty());
    }
}
