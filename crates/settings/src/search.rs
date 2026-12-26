//! Finding a row by its words.

use crate::catalogue::{Entry, Section};
use crate::sections::SECTIONS;

/// A row found, with what tells it from another row of the same title.
#[derive(Debug, Clone, Copy)]
pub struct Found {
    /// The row.
    pub entry: &'static Entry,
    /// The title of its group, when another row of the catalogue has the same title: shown
    /// beside the title, so that neither result hides the other.
    pub apart: Option<&'static str>,
}

/// The rows whose title, sentence or words hold every word of `text`, small and capital letters
/// alike, section by section in the order of the page. An empty text finds nothing.
#[must_use]
pub fn search(text: &str) -> Vec<(&'static Section, Vec<Found>)> {
    let text = text.to_lowercase();
    if text.trim().is_empty() {
        return Vec::new();
    }
    let holds = |row: &Entry| {
        let own = format!("{}\n{}\n{}", row.title, row.sentence, row.words).to_lowercase();
        text.split_whitespace().all(|word| own.contains(word))
    };
    SECTIONS
        .iter()
        .filter_map(|section| {
            let found: Vec<Found> = section
                .groups
                .iter()
                .flat_map(|group| group.rows.iter().map(move |row| (group, row)))
                .filter(|(_, row)| holds(row))
                .map(|(group, entry)| Found {
                    entry,
                    apart: has_a_twin(entry).then_some(group.title),
                })
                .collect();
            (!found.is_empty()).then_some((section, found))
        })
        .collect()
}

fn has_a_twin(entry: &Entry) -> bool {
    crate::entries().any(|other| other.title == entry.title && other.name != entry.name)
}
