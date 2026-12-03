//! Undo and redo.
//!
//! The history remembers every `Change` made to a document. Undoing a step
//! applies the opposite of each of its changes, last one first; redoing
//! applies them again in order. Nothing else is stored, so the history of a
//! long document stays small.
//!
//! Changes are grouped into steps so that one undo takes back a sensible
//! amount: a run of typing is one step, not one step per letter. The editor
//! decides where a step ends by calling `close_step`.

use crate::document::{Change, Document, TextPosition};

/// The changes made in one go, and where the cursor was before and after.
#[derive(Debug, Clone)]
struct Step {
    changes: Vec<Change>,
    before: TextPosition,
    after: TextPosition,
}

/// What has been done to a document, and what has been undone.
#[derive(Debug, Clone)]
pub struct History {
    /// Steps that can be undone, oldest first.
    done: Vec<Step>,
    /// Steps that were undone and can be redone, most recently undone last.
    undone: Vec<Step>,
    /// Whether the next change joins the last step instead of starting one.
    step_open: bool,
    /// How many steps were done when the document was last saved. `None`
    /// when that state cannot be reached any more by undoing or redoing.
    saved_at: Option<usize>,
}

impl History {
    /// The history of a document that has just been created or opened.
    pub fn new() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
            step_open: false,
            saved_at: Some(0),
        }
    }

    /// Remembers a change that has just been made. `before` and `after` are
    /// the positions of the cursor around it.
    pub fn record(&mut self, change: Change, before: TextPosition, after: TextPosition) {
        // A new change replaces whatever had been undone: there is nothing
        // to redo any more. If the saved state was among it, it is gone too.
        self.undone.clear();
        if self.saved_at.is_some_and(|saved| saved > self.done.len()) {
            self.saved_at = None;
        }

        match self.done.last_mut() {
            Some(step) if self.step_open => {
                step.changes.push(change);
                step.after = after;
            }
            _ => {
                self.done.push(Step {
                    changes: vec![change],
                    before,
                    after,
                });
                self.step_open = true;
            }
        }
    }

    /// Ends the current step: the next change will be undone separately.
    pub fn close_step(&mut self) {
        self.step_open = false;
    }

    /// Takes back the last step. Returns where the cursor was before it, or
    /// `None` if there is nothing to undo.
    pub fn undo(&mut self, document: &mut Document) -> Option<TextPosition> {
        let step = self.done.pop()?;
        for change in step.changes.iter().rev() {
            document.apply(change.inverse());
        }
        let cursor = step.before;
        self.undone.push(step);
        self.step_open = false;
        Some(cursor)
    }

    /// Makes again the last step that was undone. Returns where the cursor
    /// was after it, or `None` if there is nothing to redo.
    pub fn redo(&mut self, document: &mut Document) -> Option<TextPosition> {
        let step = self.undone.pop()?;
        for change in &step.changes {
            document.apply(*change);
        }
        let cursor = step.after;
        self.done.push(step);
        self.step_open = false;
        Some(cursor)
    }

    /// Whether there is a step to take back.
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Whether there is an undone step to make again.
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Notes that the document, as it is now, is what is on disk.
    pub fn mark_saved(&mut self) {
        self.saved_at = Some(self.done.len());
        // A change made after saving must be its own step, or undoing it
        // would also undo things that were saved.
        self.step_open = false;
    }

    /// Whether the document differs from what was last saved.
    pub fn is_modified(&self) -> bool {
        self.saved_at != Some(self.done.len())
    }
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Format;
    use crate::page::PageSetup;

    /// A document and its history, with helpers that edit like the editor does.
    struct Editor {
        document: Document,
        history: History,
        cursor: TextPosition,
    }

    impl Editor {
        fn new(text: &str) -> Self {
            let document = Document::from_text(PageSetup::letter(), text);
            let cursor = document.end();
            Self {
                document,
                history: History::new(),
                cursor,
            }
        }

        fn make(&mut self, change: Change) {
            let before = self.cursor;
            self.cursor = self.document.apply(change);
            self.history.record(change, before, self.cursor);
        }

        /// Types text at the cursor; a line break presses Enter.
        fn type_text(&mut self, text: &str) {
            for character in text.chars() {
                let change = if character == '\n' {
                    self.document.paragraph_break(self.cursor)
                } else {
                    self.document
                        .typing(self.cursor, character, Format::default())
                        .unwrap()
                };
                self.make(change);
            }
        }

        fn backspace(&mut self) {
            let change = self.document.backspace(self.cursor)[0];
            self.make(change);
        }

        fn undo(&mut self) -> bool {
            match self.history.undo(&mut self.document) {
                Some(cursor) => {
                    self.cursor = cursor;
                    true
                }
                None => false,
            }
        }

        fn redo(&mut self) -> bool {
            match self.history.redo(&mut self.document) {
                Some(cursor) => {
                    self.cursor = cursor;
                    true
                }
                None => false,
            }
        }

        fn text(&self) -> String {
            self.document.text()
        }
    }

    #[test]
    fn a_run_of_typing_is_undone_in_one_step() {
        let mut editor = Editor::new("");
        editor.type_text("hola");
        assert!(editor.undo());
        assert_eq!(editor.text(), "");
        assert_eq!(editor.cursor, TextPosition::new(0, 0));
        assert!(!editor.undo());
    }

    #[test]
    fn the_history_says_whether_there_is_something_to_undo_or_redo() {
        let mut editor = Editor::new("");
        assert!(!editor.history.can_undo() && !editor.history.can_redo());
        editor.type_text("hola");
        assert!(editor.history.can_undo() && !editor.history.can_redo());
        editor.undo();
        assert!(!editor.history.can_undo() && editor.history.can_redo());
        // A new change leaves nothing to redo.
        editor.type_text("x");
        assert!(editor.history.can_undo() && !editor.history.can_redo());
    }

    #[test]
    fn closing_a_step_makes_the_next_change_separate() {
        let mut editor = Editor::new("");
        editor.type_text("uno");
        editor.history.close_step();
        editor.type_text(" dos");
        editor.history.close_step();
        editor.type_text(" tres");

        editor.undo();
        assert_eq!(editor.text(), "uno dos");
        assert_eq!(editor.cursor, TextPosition::new(0, 7));
        editor.undo();
        assert_eq!(editor.text(), "uno");
        editor.undo();
        assert_eq!(editor.text(), "");
    }

    #[test]
    fn redo_makes_the_undone_step_again() {
        let mut editor = Editor::new("");
        editor.type_text("uno");
        editor.history.close_step();
        editor.type_text("\ndos");

        editor.undo();
        editor.undo();
        assert_eq!(editor.text(), "");
        assert!(editor.redo());
        assert_eq!(editor.text(), "uno");
        assert_eq!(editor.cursor, TextPosition::new(0, 3));
        assert!(editor.redo());
        assert_eq!(editor.text(), "uno\ndos");
        assert_eq!(editor.cursor, TextPosition::new(1, 3));
        assert!(!editor.redo());
    }

    #[test]
    fn mixed_edits_in_one_step_are_undone_in_reverse_order() {
        let mut editor = Editor::new("base");
        // Type, correct a mistake, split and join, all in one step.
        editor.type_text(" xy");
        editor.backspace();
        editor.type_text("z\n");
        editor.backspace();
        editor.type_text("!");
        assert_eq!(editor.text(), "base xz!");

        editor.undo();
        assert_eq!(editor.text(), "base");
        assert_eq!(editor.cursor, TextPosition::new(0, 4));
        editor.redo();
        assert_eq!(editor.text(), "base xz!");
    }

    #[test]
    fn a_new_change_forgets_what_was_undone() {
        let mut editor = Editor::new("");
        editor.type_text("uno");
        editor.undo();
        editor.type_text("dos");
        assert!(!editor.redo());
        assert_eq!(editor.text(), "dos");
    }

    #[test]
    fn the_document_is_modified_until_it_matches_what_was_saved() {
        let mut editor = Editor::new("hola");
        assert!(!editor.history.is_modified());

        editor.type_text("!");
        assert!(editor.history.is_modified());
        editor.undo();
        assert!(!editor.history.is_modified());
        editor.redo();
        assert!(editor.history.is_modified());

        editor.history.mark_saved();
        assert!(!editor.history.is_modified());
        // Undoing past the save makes it differ from the file again.
        editor.undo();
        assert!(editor.history.is_modified());
        editor.redo();
        assert!(!editor.history.is_modified());
    }

    #[test]
    fn typing_after_a_save_is_its_own_step() {
        let mut editor = Editor::new("");
        editor.type_text("uno");
        editor.history.mark_saved();
        editor.type_text(" dos");
        assert!(editor.history.is_modified());

        editor.undo();
        assert_eq!(editor.text(), "uno");
        assert!(!editor.history.is_modified());
    }

    #[test]
    fn a_saved_state_that_was_undone_and_overwritten_cannot_come_back() {
        let mut editor = Editor::new("");
        editor.type_text("uno");
        editor.history.mark_saved();
        editor.undo();
        editor.type_text("dos");
        // Back to an empty document, but the file on disk says "uno".
        editor.undo();
        assert_eq!(editor.text(), "");
        assert!(editor.history.is_modified());
        editor.redo();
        assert!(editor.history.is_modified());
    }
}
