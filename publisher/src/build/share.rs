//! The images that links to match and team pages show: a match's score, and a team's
//! season with its chances. Every other page has `share.png`.

mod canvas;
#[cfg(test)]
mod tests;
mod wordmark;

use std::fmt::Write;
use std::sync::LazyLock;

use jiff::civil::Date;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::layout::Image;
use super::team_chances::Chances;
use super::{Page, hex, numbers, stage, statics};
use crate::catalog::Stage;
use canvas::{At, Canvas, HEIGHT, Ink, Shape, Style, WIDTH, Weight};

/// The folder that the images are in.
pub const FOLDER: &str = "/share/";

const MEDIUM: &str = include_str!("../../fonts/saira-medium.json");
const BOLD: &str = include_str!("../../fonts/saira-bold.json");
const WORDMARK: &str = include_str!("../../templates/brand.html");

/// Everything that makes an image from its card.
const DRAWING: [&[u8]; 7] = [
    include_bytes!("share.rs"),
    include_bytes!("share/canvas.rs"),
    include_bytes!("share/wordmark.rs"),
    include_bytes!("team_chances.rs"),
    WORDMARK.as_bytes(),
    MEDIUM.as_bytes(),
    BOLD.as_bytes(),
];

static DRAWING_FINGERPRINT: LazyLock<String> = LazyLock::new(|| {
    let mut hash = Sha256::new();
    for part in DRAWING {
        hash.update(part);
    }
    hex(&hash.finalize())
});

/// The engine plays out the chances. Its address changes with it.
static ENGINE: LazyLock<String> = LazyLock::new(|| statics::address("engine.wasm"));

/// What an image says.
#[derive(Serialize, Clone)]
pub struct Card<'a> {
    heading: String,
    body: Body<'a>,
    /// The line at the bottom.
    note: Option<String>,
}

#[derive(Serialize, Clone)]
enum Body<'a> {
    Match {
        /// Home first.
        names: [&'a str; 2],
        score: Option<[u32; 2]>,
        winner: Option<usize>,
    },
    Team {
        name: &'a str,
        summary: Option<String>,
        figures: Figures,
    },
}

/// The large numbers on a team's image, each over a label.
#[derive(Serialize, Clone)]
enum Figures {
    Known(Vec<(String, &'static str)>),
    /// They are played out only if the image or its page is drawn.
    Chances(Chances),
}

/// A match, for [`Card::of_match`].
pub struct MatchFacts<'a> {
    pub stage: &'a Stage,
    pub round: Option<&'static str>,
    pub day: Date,
    pub names: [&'a str; 2],
    pub score: Option<[u32; 2]>,
    pub shootout: Option<[u32; 2]>,
    pub extra_time: bool,
    pub abandoned: bool,
    pub xg: Option<[f64; 2]>,
}

/// A team's season, for [`Card::of_team`].
pub struct TeamFacts<'a> {
    pub stage: &'a Stage,
    pub name: &'a str,
    /// None until the season has a result.
    pub standing: Option<Standing>,
    /// Whether it won the season's Playoffs.
    pub is_champion: bool,
    /// While the season isn't over.
    pub chances: Option<Chances>,
    pub through: Option<Date>,
}

pub struct Standing {
    /// None if the rules can't tell it from another team's.
    pub place: Option<usize>,
    pub points: i32,
    /// Wins, draws, and losses.
    pub record: [i32; 3],
    /// A sentence about what its place earned, once the season is over.
    pub earned: Option<String>,
}

impl<'a> Card<'a> {
    /// A match to come has no chances on it, on purpose: they change with every result,
    /// and so would the image of each match that is left.
    pub fn of_match(facts: &MatchFacts<'a>) -> Self {
        let mut heading = heading(facts.stage);
        if let Some(round) = facts.round {
            // Rounds are named for all of their matches, such as "Semifinals".
            let _ = write!(heading, " · {}", round.trim_end_matches('s'));
        }
        let mut note = facts.day.strftime("%a, %b %-d").to_string();
        if facts.abandoned {
            note.push_str(" · Abandoned");
        }
        if let (Some(_), Some(xg)) = (facts.score, facts.xg) {
            let [home, away] = xg.map(numbers::decimal);
            let _ = write!(note, " · xG {home}–{away}");
        }
        if let Some(shootout) = facts.shootout {
            let _ = write!(note, " · {}", stage::shootout_text(shootout));
        } else if facts.extra_time {
            let _ = write!(note, " · {}", stage::AFTER_EXTRA_TIME);
        }
        let winner = facts
            .score
            .and_then(|score| stage::winner(score, facts.shootout));
        Self {
            heading,
            body: Body::Match {
                names: facts.names,
                score: facts.score,
                winner,
            },
            note: Some(note),
        }
    }

    pub fn of_team(facts: TeamFacts<'a>) -> Self {
        let standing = facts.standing;
        let place = standing.as_ref().and_then(|standing| standing.place);
        let place = place.map(numbers::ordinal);
        let points = |points: i32| if points == 1 { "Point" } else { "Points" };
        let (summary, figures, note) = if let Some(chances) = facts.chances {
            let summary = standing.map(|standing| {
                let points = format!(
                    "{} {}",
                    standing.points,
                    points(standing.points).to_lowercase()
                );
                place.map_or(points.clone(), |place| format!("{place} place · {points}"))
            });
            let through = facts.through;
            let through = through.map(|day| day.strftime("Through %b %-d").to_string());
            (summary, Figures::Chances(chances), through)
        } else {
            let mut figures = Vec::new();
            figures.extend(place.map(|place| (place, "Place")));
            let mut earned = None;
            let is_first = standing
                .as_ref()
                .is_some_and(|standing| standing.place == Some(1));
            if let Some(standing) = standing {
                let [wins, draws, losses] = standing.record;
                figures.push((standing.points.to_string(), points(standing.points)));
                figures.push((format!("{wins}–{draws}–{losses}"), "Wins–draws–losses"));
                earned = standing.earned;
            }
            let earned = earned.map(|earned| earned.trim_end_matches('.').to_owned());
            // What else its place earned led to this.
            let note = match (facts.is_champion, is_first) {
                (true, true) => Some("Won the championship and the Shield".into()),
                (true, false) => Some("Won the championship".into()),
                (false, _) => earned,
            };
            (None, Figures::Known(figures), note)
        };
        Self {
            heading: heading(facts.stage),
            body: Body::Team {
                name: facts.name,
                summary,
                figures,
            },
            note,
        }
    }

    /// Where the image of the page at an address is. Its name has the fingerprint of
    /// everything it is drawn from, so sites that keep an image by its address get the
    /// new one when it changes.
    pub fn address(&self, page: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(DRAWING_FINGERPRINT.as_bytes());
        if let Body::Team {
            figures: Figures::Chances(_),
            ..
        } = self.body
        {
            hash.update(ENGINE.as_bytes());
        }
        hash.update(serde_json::to_vec(self).expect("a card is plain data"));
        let page = page.trim_start_matches('/');
        format!("{FOLDER}{page}.{}.png", hex(&hash.finalize()[..6]))
    }

    /// Plans the image of the page at an address.
    pub fn plan(self, page: &str) -> (String, Page<'a>) {
        (self.address(page), Page::image(self, draw))
    }

    /// The image, as the page at an address links it.
    pub fn link(&self, page: &str) -> Image {
        Image {
            address: self.address(page),
            alt: self.words(),
        }
    }

    /// What the image says, for people who can't see it.
    fn words(&self) -> String {
        let mut words = match &self.body {
            Body::Match {
                names: [home, away],
                score: Some([home_goals, away_goals]),
                ..
            } => format!("{home} {home_goals}, {away} {away_goals}. "),
            Body::Match {
                names: [home, away],
                score: None,
                ..
            } => format!("{home} vs {away}. "),
            Body::Team { name, .. } => format!("{name}. "),
        };
        let _ = write!(words, "{}.", self.heading);
        if let Body::Team {
            summary, figures, ..
        } = &self.body
        {
            if let Some(summary) = summary {
                let _ = write!(words, " {summary}.");
            }
            let figures = figures.texts();
            if !figures.is_empty() {
                let figures = figures.iter();
                let figures = figures.map(|(value, label)| format!("{label}: {value}"));
                let _ = write!(words, " {}.", figures.collect::<Vec<_>>().join(", "));
            }
        }
        if let Some(note) = &self.note {
            let _ = write!(words, " {note}.");
        }
        words
    }
}

impl Figures {
    fn texts(&self) -> Vec<(String, &'static str)> {
        match self {
            Self::Known(figures) => figures.clone(),
            Self::Chances(chances) => chances.main(),
        }
    }
}

/// The wordmark beside it says NWSL.
fn heading(stage: &Stage) -> String {
    format!("{} {}", stage.season, stage.label())
}

/// How far text stays from the sides.
const MARGIN: f32 = 72.0;
#[expect(clippy::cast_precision_loss, reason = "it is small")]
const RIGHT: f32 = WIDTH as f32 - MARGIN;
const ACROSS: f32 = RIGHT - MARGIN;
const MARK_SCALE: f32 = 2.0;
const STRIPE: f32 = 16.0;

/// What every image has.
static BASE: LazyLock<Canvas> = LazyLock::new(|| {
    let mut canvas = Canvas::new();
    #[expect(clippy::cast_precision_loss, reason = "it is small")]
    let (width, top) = (WIDTH as f32, HEIGHT as f32 - STRIPE);
    let stripe = Shape::rectangle([0.0, top], [width, STRIPE]);
    canvas.fill(&stripe, Ink::Watermelon);
    let left = RIGHT - wordmark::WIDTH * MARK_SCALE;
    wordmark::draw(&mut canvas, [left, 56.0], MARK_SCALE);
    canvas
});

fn draw(card: &Card) -> Result<Vec<u8>, String> {
    let style = |weight, size, ink| Style { weight, size, ink };
    let small = style(Weight::Medium, 44.0, Ink::Mist);
    let left = At::Left(MARGIN);
    let mut canvas = BASE.clone();
    let beside_mark = ACROSS - wordmark::WIDTH * MARK_SCALE - 48.0;
    let heading = small.fit(&card.heading, beside_mark);
    canvas.text(&card.heading, left, 104.0, heading);
    match &card.body {
        Body::Match {
            names,
            score,
            winner,
        } => {
            for (side, baseline) in [(0, 300.0), (1, 444.0)] {
                let ink = if winner.is_some_and(|winner| winner != side) {
                    Ink::Faint
                } else {
                    Ink::White
                };
                let mut room = ACROSS;
                if let Some(score) = score {
                    let goals = score[side].to_string();
                    let style = style(Weight::Bold, 136.0, ink);
                    canvas.text(&goals, At::Right(RIGHT), baseline + 12.0, style);
                    room -= style.width(&goals) + 48.0;
                }
                let name = names[side];
                let style = style(Weight::Bold, 92.0, ink).fit(name, room);
                canvas.text(name, left, baseline, style);
            }
        }
        Body::Team {
            name,
            summary,
            figures,
        } => {
            let title = style(Weight::Bold, 104.0, Ink::White).fit(name, ACROSS);
            canvas.text(name, left, 252.0, title);
            if let Some(summary) = summary {
                let summary_style = style(Weight::Medium, 52.0, Ink::White);
                canvas.text(summary, left, 328.0, summary_style.fit(summary, ACROSS));
            }
            let figures = figures.texts();
            #[expect(clippy::cast_precision_loss, reason = "there are few")]
            let column = ACROSS / figures.len().max(1) as f32;
            let mut x = MARGIN;
            for (value, label) in &figures {
                let value_style = style(Weight::Bold, 92.0, Ink::Teal).fit(value, column - 24.0);
                canvas.text(value, At::Left(x), 444.0, value_style);
                let label_style = style(Weight::Medium, 36.0, Ink::Mist).fit(label, column - 24.0);
                canvas.text(label, At::Left(x), 492.0, label_style);
                x += column;
            }
        }
    }
    if let Some(note) = &card.note {
        canvas.text(note, left, 568.0, small.fit(note, ACROSS));
    }
    canvas.png()
}
