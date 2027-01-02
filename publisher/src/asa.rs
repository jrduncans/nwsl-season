//! Asks American Soccer Analysis for data. Whether to believe an answer is
//! [`sync`](crate::sync)'s decision.

use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use crate::catalog::Stage;

pub const URL: &str = "https://app.americansocceranalysis.com/api/v1";

/// Far more than a season, so only a broken answer is larger.
const MAX_BYTES: u64 = 4 << 20;
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Deserialize, Clone, Debug)]
pub struct MatchRow {
    #[serde(rename = "game_id")]
    pub id: String,
    #[serde(
        rename = "date_time_utc",
        default,
        deserialize_with = "optional_timestamp"
    )]
    pub kickoff: Option<Timestamp>,
    pub matchday: Option<u32>,
    /// Empty when ASA doesn't know the team yet.
    #[serde(rename = "home_team_id", default, deserialize_with = "or_empty")]
    pub home: String,
    #[serde(rename = "away_team_id", default, deserialize_with = "or_empty")]
    pub away: String,
    pub stadium_id: Option<String>,
    pub status: String,
    pub home_score: Option<u32>,
    pub away_score: Option<u32>,
    pub expanded_minutes: Option<u32>,
    pub knockout_game: Option<bool>,
    pub extra_time: Option<bool>,
    pub penalties: Option<bool>,
    pub home_penalties: Option<u32>,
    pub away_penalties: Option<u32>,
    #[serde(default, deserialize_with = "optional_timestamp")]
    pub last_updated_utc: Option<Timestamp>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TeamRow {
    #[serde(rename = "team_id")]
    pub id: String,
    #[serde(rename = "team_name", default, deserialize_with = "or_empty")]
    pub name: String,
    #[serde(rename = "team_short_name", default, deserialize_with = "or_empty")]
    pub short_name: String,
    #[serde(rename = "team_abbreviation", default, deserialize_with = "or_empty")]
    pub code: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct StadiumRow {
    #[serde(rename = "stadium_id")]
    pub id: String,
    #[serde(rename = "stadium_name", default, deserialize_with = "or_empty")]
    pub name: String,
    #[serde(rename = "province", default, deserialize_with = "or_empty")]
    pub state: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct XgRow {
    #[serde(rename = "game_id")]
    pub id: String,
    #[serde(rename = "home_team_id")]
    pub home: String,
    #[serde(rename = "away_team_id")]
    pub away: String,
    pub home_team_xgoals: f64,
    pub away_team_xgoals: f64,
    pub home_xpoints: Option<f64>,
    pub away_xpoints: Option<f64>,
}

/// One team's penalty kicks in one match. Both teams' rows describe both sides.
#[derive(Deserialize, Clone, Debug)]
pub struct PenaltyRow {
    #[serde(rename = "game_id")]
    pub id: String,
    #[serde(rename = "team_id")]
    pub team: String,
    pub xgoals_for: f64,
    pub xgoals_against: f64,
    pub shots_for: u32,
    pub shots_against: u32,
    pub goals_for: u32,
    pub goals_against: u32,
}

/// A shot, or a kick in a shootout. Own goals aren't listed.
#[derive(Deserialize, Clone, Debug)]
pub struct ShotRow {
    #[serde(rename = "game_id")]
    pub id: String,
    #[serde(rename = "team_id")]
    pub team: String,
    pub period_id: u32,
    pub game_minute: u32,
    pub expanded_minute: u32,
    pub shot_order: u32,
    /// 0 or 1.
    pub goal: u32,
    pub pattern_of_play: Option<String>,
    pub shot_xg: f64,
    pub shot_psxg: Option<f64>,
    pub home_score: u32,
    pub away_score: u32,
    /// Players' names. ASA's `"0"` says that nobody assisted.
    pub shooter_player_name: Option<String>,
    pub assist_player_name: Option<String>,
}

/// The passes that a team and its opponent tried from one third of the field in one match.
/// Both teams' rows describe both sides.
#[derive(Deserialize, Clone, Debug)]
pub struct PassingRow {
    #[serde(rename = "game_id")]
    pub id: String,
    #[serde(rename = "team_id")]
    pub team: String,
    pub attempted_passes_for: u32,
    /// From 0 to 1, whatever its name says, and rounded to four places.
    pub pass_completion_percentage_for: Option<f64>,
    pub attempted_passes_against: u32,
}

/// Reads an answer, which is always a list.
pub fn rows<T: DeserializeOwned>(answer: &str) -> Result<Vec<T>, String> {
    serde_json::from_str(answer).map_err(|error| format!("it can't be read: {error}"))
}

pub struct Client {
    url: String,
    agent: ureq::Agent,
    /// The wait before asking again after each failure, then giving up.
    retry_after: Vec<Duration>,
}

/// ASA's names for the thirds of the field, from the passing team's own.
pub const THIRDS: [&str; 3] = ["Defensive", "Middle", "Attacking"];

/// ASA lists only finished matches unless it is asked for the rest.
const EVERY_STATUS: (&str, &str) = ("status", "Abandoned,FullTime,PreMatch");

impl Client {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .http_status_as_error(false)
                .max_redirects(0)
                .build()
                .into(),
            retry_after: vec![Duration::from_millis(250), Duration::from_secs(1)],
        }
    }

    #[must_use]
    pub fn without_waiting(mut self) -> Self {
        self.retry_after.fill(Duration::ZERO);
        self
    }

    pub fn teams(&self) -> Result<String, String> {
        self.get("/nwsl/teams", &[])
    }

    pub fn stadiums(&self) -> Result<String, String> {
        self.get("/nwsl/stadia", &[])
    }

    /// The matches in a stage with these IDs, or all of them if none are given.
    pub fn matches(&self, stage: &Stage, ids: &[String]) -> Result<String, String> {
        self.get_matches("/nwsl/games", stage, ids, &[EVERY_STATUS])
    }

    /// The same matches' xG.
    pub fn xg(&self, stage: &Stage, ids: &[String]) -> Result<String, String> {
        self.get_matches("/nwsl/games/xgoals", stage, ids, &[])
    }

    /// The shots in the matches with these IDs. It can't be asked about a stage.
    pub fn shots(&self, ids: &[String]) -> Result<String, String> {
        self.get("/nwsl/games/shots", &[("game_id", &ids.join(","))])
    }

    fn get_matches(
        &self,
        path: &str,
        stage: &Stage,
        ids: &[String],
        more: &[(&str, &str)],
    ) -> Result<String, String> {
        let ids = ids.join(",");
        let mut query = [&whole(stage)[..], more].concat();
        if !ids.is_empty() {
            query.push(("game_id", &ids));
        }
        self.get(path, &query)
    }

    /// Each team's penalty kicks in every match of a stage, or in those between
    /// two dates. It can't be asked about IDs: ASA answers that with an error.
    pub fn penalties(&self, stage: &Stage, dates: Option<[Date; 2]>) -> Result<String, String> {
        let [season, name] = whole(stage);
        let dates = dates.map(between);
        let mut query = vec![("split_by_games", "true"), ("shot_pattern", "Penalty")];
        match &dates {
            None => query.extend([season, name]),
            Some([first, last]) => {
                query.extend([name, ("start_date", first), ("end_date", last)]);
            }
        }
        self.get("/nwsl/teams/xgoals", &query)
    }

    /// Each team's passes from one of the [`THIRDS`] in the matches of a stage between two
    /// dates. It can't be asked about IDs either.
    pub fn passing(&self, stage: &Stage, dates: [Date; 2], third: &str) -> Result<String, String> {
        let [_, name] = whole(stage);
        let [first, last] = &between(dates);
        let query = [
            ("split_by_games", "true"),
            name,
            ("start_date", first),
            ("end_date", last),
            ("pass_origin_third", third),
        ];
        self.get("/nwsl/teams/xpass", &query)
    }

    /// Asks once, and again if ASA couldn't be reached or was having trouble.
    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<String, String> {
        let mut waits = self.retry_after.iter();
        loop {
            let (error, worth_retrying) = match self.get_once(path, query) {
                Ok(answer) => return Ok(answer),
                Err(failure) => failure,
            };
            match waits.next() {
                Some(&wait) if worth_retrying => thread::sleep(wait),
                _ => return Err(format!("ASA {path}: {error}")),
            }
        }
    }

    fn get_once(&self, path: &str, query: &[(&str, &str)]) -> Result<String, (String, bool)> {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.url))
            .query_pairs(query.iter().copied())
            .call()
            .map_err(|error| (error.to_string(), true))?;
        let status = response.status();
        if !status.is_success() {
            let trouble = status.is_server_error() || matches!(status.as_u16(), 408 | 425 | 429);
            return Err((format!("answered HTTP {}", status.as_u16()), trouble));
        }
        response
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_string()
            .map_err(|error| (error.to_string(), true))
    }
}

fn between(dates: [Date; 2]) -> [String; 2] {
    dates.map(|date| date.to_string())
}

fn whole(stage: &Stage) -> [(&'static str, &'static str); 2] {
    [
        ("season_name", stage.season),
        ("stage_name", stage.asa_name()),
    ]
}

/// Reads ASA's times, such as `2016-09-26 01:30:00 UTC`.
fn parse_timestamp(text: &str) -> Result<Timestamp, jiff::Error> {
    let Some(text) = text.strip_suffix(" UTC") else {
        return text.parse();
    };
    TimeZone::UTC.to_timestamp(text.parse::<DateTime>()?)
}

fn optional_timestamp<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Timestamp>, D::Error> {
    match or_empty(deserializer)?.as_str() {
        "" => Ok(None),
        text => parse_timestamp(text)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

fn or_empty<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}
