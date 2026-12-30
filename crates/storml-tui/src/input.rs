//! UTF-8 safe single-line text input with char-index cursor (`Left`/`Right`/`Home`/`End`/`Del`/`Ctrl+U`/`Ctrl+W`).

use crossterm::event::{KeyCode, KeyModifiers};

#[derive(Clone, Debug, Default)]
pub struct TextInput {
    pub value: String,
    /// Cursor position in Unicode scalar values (`0..=self.char_len()`).
    pub cursor: usize,
}

impl TextInput {
    pub fn new(initial: impl Into<String>) -> Self {
        let value = initial.into();
        let cursor = value.chars().count();
        Self { value, cursor }
    }

    pub fn char_len(&self) -> usize {
        self.value.chars().count()
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_idx)
            .map_or(self.value.len(), |(b, _)| b)
    }

    pub fn insert(&mut self, c: char) {
        let idx = self.byte_index(self.cursor);
        self.value.insert(idx, c);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_index(self.cursor);
        let start = self.byte_index(self.cursor - 1);
        self.value.replace_range(start..end, "");
        self.cursor -= 1;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.char_len() {
            return;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.cursor + 1);
        self.value.replace_range(start..end, "");
    }

    pub fn delete_word_back(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let chars: Vec<char> = self.value.chars().collect();
        let mut target = self.cursor;
        while target > 0 && chars[target - 1].is_whitespace() {
            target -= 1;
        }
        while target > 0 && !chars[target - 1].is_whitespace() {
            target -= 1;
        }
        let start = self.byte_index(target);
        let end = self.byte_index(self.cursor);
        self.value.replace_range(start..end, "");
        self.cursor = target;
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    pub fn handle_key(&mut self, code: KeyCode, mods: KeyModifiers) -> bool {
        match (code, mods) {
            (KeyCode::Left, _) => {
                self.cursor = self.cursor.saturating_sub(1);
                true
            }
            (KeyCode::Right, _) => {
                self.cursor = (self.cursor + 1).min(self.char_len());
                true
            }
            (KeyCode::Home, _) | (KeyCode::Char('a'), KeyModifiers::CONTROL) => {
                self.cursor = 0;
                true
            }
            (KeyCode::End, _) | (KeyCode::Char('e'), KeyModifiers::CONTROL) => {
                self.cursor = self.char_len();
                true
            }
            (KeyCode::Char('u'), KeyModifiers::CONTROL) => {
                self.clear();
                true
            }
            (KeyCode::Char('w'), KeyModifiers::CONTROL) => {
                self.delete_word_back();
                true
            }
            (KeyCode::Backspace, _) => {
                self.backspace();
                true
            }
            (KeyCode::Delete, _) => {
                self.delete();
                true
            }
            (KeyCode::Char(c), m) if !m.contains(KeyModifiers::CONTROL) && !m.contains(KeyModifiers::ALT) => {
                self.insert(c);
                true
            }
            _ => false,
        }
    }

    /// Returns `(before_cursor, cursor_char_or_space, after_cursor)` for rendering a block cursor.
    pub fn split_at_cursor(&self) -> (&str, &str, &str) {
        let b = self.byte_index(self.cursor);
        let before = &self.value[..b];
        if b >= self.value.len() {
            (before, " ", "")
        } else {
            let next_b = self.byte_index(self.cursor + 1);
            (before, &self.value[b..next_b], &self.value[next_b..])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_cursor_navigation_and_editing() {
        let mut inp = TextInput::new("Hồn lửa");
        assert_eq!(inp.cursor, 7);
        inp.handle_key(KeyCode::Left, KeyModifiers::NONE);
        inp.handle_key(KeyCode::Left, KeyModifiers::NONE);
        inp.handle_key(KeyCode::Char('X'), KeyModifiers::NONE);
        assert_eq!(inp.value, "Hồn lXửa");
        inp.handle_key(KeyCode::Home, KeyModifiers::NONE);
        inp.handle_key(KeyCode::Delete, KeyModifiers::NONE);
        assert_eq!(inp.value, "ồn lXửa");
    }
}
