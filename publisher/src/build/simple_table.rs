//! A table of results alone, as `simple_table.html` shows it.

use nwsl_engine::standings::Record;

use super::numbers::signed;
use super::stage::TeamText;

pub struct Row {
    /// A dash if it has none.
    pub place: String,
    pub team: TeamText,
    /// The address of its page, if it has one.
    pub path: Option<String>,
    pub record: Record,
    pub goal_difference: String,
}

impl Row {
    pub fn new(place: Option<usize>, team: TeamText, path: Option<String>, record: Record) -> Self {
        Self {
            place: place.map_or("–".into(), |place| place.to_string()),
            team,
            path,
            goal_difference: signed(&record.goal_difference().to_string()),
            record,
        }
    }
}
