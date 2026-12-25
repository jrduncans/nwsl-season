//! The choices and sortable columns that `controls.html` draws.

use super::text::{both, non_penalty};

/// A choice of what to show. `explore.js` applies it.
#[expect(clippy::struct_excessive_bools, reason = "the choices are unrelated")]
pub struct Segmented {
    pub legend: &'static str,
    pub name: &'static str,
    /// The form it belongs to, if it's outside it.
    pub form: &'static str,
    /// Whether it decides what the chart is about.
    pub subject: bool,
    pub inline: bool,
    /// Whether its legend is only for screen readers, because its options say
    /// enough.
    pub unlabeled: bool,
    pub hidden: bool,
    /// Each option's value and label.
    pub options: &'static [(&'static str, &'static str)],
    pub chosen: &'static str,
}

impl Segmented {
    pub const fn new(
        legend: &'static str,
        name: &'static str,
        form: &'static str,
        options: &'static [(&'static str, &'static str)],
        chosen: &'static str,
    ) -> Self {
        Self {
            legend,
            name,
            form,
            subject: false,
            inline: false,
            unlabeled: false,
            hidden: false,
            options,
            chosen,
        }
    }

    pub const fn subject(self) -> Self {
        Self {
            subject: true,
            ..self
        }
    }

    pub const fn inline(self) -> Self {
        Self {
            inline: true,
            ..self
        }
    }

    pub const fn unlabeled(self) -> Self {
        Self {
            unlabeled: true,
            ..self
        }
    }

    pub const fn hidden(self) -> Self {
        Self {
            hidden: true,
            ..self
        }
    }
}

/// A table's column, whose heading sorts by it.
pub struct Column {
    pub key: &'static str,
    label: &'static str,
    /// What it sorts by, which must contain the label: people who control a browser by
    /// voice say the words they see.
    pub description: &'static str,
    /// Whether its text names the basis.
    pub by_basis: bool,
    /// For `aria-sort`.
    pub sort: &'static str,
}

impl Column {
    pub const fn new(key: &'static str, label: &'static str, description: &'static str) -> Self {
        Self {
            key,
            label,
            description,
            by_basis: false,
            sort: "none",
        }
    }

    pub const fn by_basis(self) -> Self {
        Self {
            by_basis: true,
            ..self
        }
    }

    pub const fn sorted(self, sort: &'static str) -> Self {
        Self { sort, ..self }
    }

    pub fn description_without_penalties(&self) -> String {
        non_penalty(self.description)
    }

    pub fn label_html(&self) -> String {
        if self.by_basis {
            both(self.label)
        } else {
            self.label.to_owned()
        }
    }
}
