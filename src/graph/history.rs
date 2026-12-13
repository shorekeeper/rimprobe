//! Undo history of a list, and what a step of the list of the graph keeps.
//!
//! `History` holds whole states of a list and not differences: a list holds
//! tens of rows and the history is bounded in steps, so the states cost
//! less than the bookkeeping of differences would. It does not know what a
//! state is; the scene keeps its list in one as well.
//!
//! A state that was taken back can be repeated until the next action is
//! recorded.
//!
//! ## Steps of the graph
//!
//! A step is the list as it stood before an action on it: the order of the
//! rows, for every row what an action can change, and the labels of the
//! axes. Restoring a step puts back the colour, the visibility, the style,
//! the parameter range and the slider limits of every row.
//!
//! The text of a row is in a step for one purpose, to bring back a row that
//! was removed. A row that is still in the list when a step is restored
//! keeps its text as it stands: typing has the history of the editable line
//! it happens in.

use crate::gui::widgets::SliderRange;
use crate::render::Color;

use super::{LineStyle, Row};

/// Most steps kept. The oldest are dropped first.
const MAX_STEPS: usize = 64;

/// What a step keeps of one row.
#[derive(Debug, PartialEq)]
pub(super) struct Saved {
    /// Identity of the row, by which a row that is still in the list is
    /// found.
    pub(super) id: u32,
    pub(super) text: String,
    pub(super) color: Color,
    pub(super) visible: bool,
    pub(super) style: Option<LineStyle>,
    pub(super) range: [String; 2],
    pub(super) slider: SliderRange,
}

impl Saved {
    pub(super) fn of(row: &Row) -> Saved {
        Saved {
            id: row.id,
            text: row.text.clone(),
            color: row.color,
            visible: row.visible,
            style: row.style,
            range: row.range.clone(),
            slider: row.slider,
        }
    }
}

/// The list of the graph and the labels of its axes at one moment.
#[derive(Debug, PartialEq)]
pub(super) struct Step {
    pub(super) rows: Vec<Saved>,
    pub(super) labels: [String; 2],
}

impl Step {
    /// True when restoring this step over `other` would change nothing: the
    /// same rows in the same order with everything but their texts equal,
    /// and the same labels.
    pub(super) fn matches(&self, other: &Step) -> bool {
        let same = |a: &Saved, b: &Saved| {
            a.id == b.id
                && a.color == b.color
                && a.visible == b.visible
                && a.style == b.style
                && a.range == b.range
                && a.slider == b.slider
        };
        self.labels == other.labels
            && self.rows.len() == other.rows.len()
            && self.rows.iter().zip(&other.rows).all(|(a, b)| same(a, b))
    }
}

pub struct History<T> {
    /// States to return to, the newest last.
    done: Vec<T>,
    /// States that were left by stepping back, the newest last.
    undone: Vec<T>,
}

impl<T> History<T> {
    pub fn new() -> History<T> {
        History { done: Vec::new(), undone: Vec::new() }
    }

    /// Records the state as it stands before an action. States that could
    /// be repeated are dropped.
    pub fn record(&mut self, before: T) {
        self.undone.clear();
        if self.done.len() == MAX_STEPS {
            self.done.remove(0);
        }
        self.done.push(before);
    }

    /// Steps back: returns the state to restore and keeps `current`, the
    /// state as it stands, to be repeated. `None` when no step is left.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let step = self.done.pop()?;
        self.undone.push(current);
        Some(step)
    }

    /// Steps forward again: returns the state to restore and keeps
    /// `current` to be taken back. `None` when nothing was taken back.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let step = self.undone.pop()?;
        self.done.push(current);
        Some(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Step of one row that is told apart by its identity.
    fn list(mark: u32) -> Step {
        let range = [String::new(), String::new()];
        let slider = SliderRange { min: 0.0, max: 1.0, step: 0.0 };
        let (text, color) = (String::new(), Color::hex(0));
        let rows = vec![Saved { id: mark, text, color, visible: true, style: None, range, slider }];
        Step { rows, labels: [String::new(), String::new()] }
    }

    #[test]
    fn steps_go_back_and_forth_until_an_action_is_recorded() {
        let mut history = History::new();
        history.record(list(1));
        history.record(list(2));
        assert_eq!(history.undo(list(3)), Some(list(2)));
        assert_eq!(history.undo(list(2)), Some(list(1)));
        assert_eq!(history.undo(list(1)), None);
        assert_eq!(history.redo(list(1)), Some(list(2)));
        assert_eq!(history.redo(list(2)), Some(list(3)));
        assert_eq!(history.redo(list(3)), None);

        // A new action drops what could be repeated.
        history.undo(list(3));
        history.record(list(2));
        assert_eq!(history.redo(list(4)), None);
    }

    #[test]
    fn the_oldest_steps_are_dropped() {
        let mut history = History::new();
        for mark in 0..2 * MAX_STEPS as u32 {
            history.record(list(mark));
        }
        let mut back = 0;
        while history.undo(list(0)).is_some() {
            back += 1;
        }
        assert_eq!(back, MAX_STEPS);
    }

    #[test]
    fn steps_match_when_only_a_text_differs() {
        let (mut a, b) = (list(1), list(1));
        a.rows[0].text = "typed".to_string();
        assert!(a.matches(&b));
        a.rows[0].range[1] = "6 pi".to_string();
        assert!(!a.matches(&b));
        let mut c = list(1);
        c.labels[0] = "f".to_string();
        assert!(!c.matches(&b) && !list(2).matches(&b));
    }
}