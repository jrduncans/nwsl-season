//! The clinching page of each team that can still make the playoffs, such as
//! `/seasons/2026/regular-season/clinching/gotham-fc`, once the matches left are
//! few enough to answer for the rest of the season, and the data file that they
//! and the browser share, `clinching/data/team.json`.
//!
//! The season engine draws each page's contents from that file ([`clinching_team`]),
//! and the browser draws them again from the same file when a visitor assumes results.

use std::cell::OnceCell;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::clinching_team::{self, Answer, Data, Request};
use nwsl_engine::forecast::Forecast;
use serde::{Serialize, Serializer};

use super::layout::Layout;
use super::stage::{self, CLINCHING, Phase, Pickers};
use super::{Input, Page as Planned};
use crate::catalog::Stage;

/// Below a stage's address.
const DATA: &str = "/clinching/data/team.json";

#[derive(Template)]
#[template(path = "clinching_team.html")]
struct Page<'a> {
    layout: Layout,
    pickers: &'a Pickers,
    name: &'a str,
    team: &'a str,
    address: &'a str,
    matchday: &'a str,
    data: &'a str,
    options: Vec<TeamOption>,
    contents: String,
}

/// A team in the picker.
pub struct TeamOption {
    pub name: String,
    pub path: String,
    pub selected: bool,
}

/// A team that can still make the playoffs.
#[derive(Serialize, Clone)]
pub struct Contender {
    pub id: String,
    pub name: String,
    /// Its page's address.
    pub address: String,
}

/// What a team's page is drawn from.
#[derive(Serialize)]
struct Facts {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    pickers: Pickers,
    team: String,
    contenders: Vec<Contender>,
    shared: Shared,
}

/// The data that every team's page shares, and what the engine makes of it, worked
/// out for the first page that is drawn. The data decides the rest, so it's the
/// only fact.
#[derive(Clone)]
struct Shared(Rc<SharedData>);

struct SharedData {
    data: Data,
    forecast: OnceCell<Result<Option<Forecast>, String>>,
}

impl Serialize for Shared {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.data.serialize(serializer)
    }
}

impl Shared {
    /// The chances with no result assumed.
    fn forecast(&self) -> Result<Option<Forecast>, String> {
        let shared = &self.0;
        let forecast = &shared.forecast;
        let forecast = forecast.get_or_init(|| shared.data.baseline_forecast());
        forecast.clone()
    }
}

/// Plans each contender's page, and `team.json`. `data` has the default model's
/// forecast.
pub fn pages<'a>(
    stage: &'static Stage,
    phase: Phase,
    input: &Input,
    data: Data,
    contenders: &[Contender],
) -> Vec<(String, Planned<'a>)> {
    let shared = Shared(Rc::new(SharedData {
        data,
        forecast: OnceCell::new(),
    }));
    let mut pages = vec![(
        format!("{}{DATA}", stage.path()),
        Planned::data(shared.clone(), |shared| super::json(&shared.0.data)),
    )];
    for contender in contenders {
        let facts = Facts {
            stage,
            phase,
            pickers: Pickers::new(input, stage, ""),
            team: contender.id.clone(),
            contenders: contenders.to_vec(),
            shared: shared.clone(),
        };
        pages.push((contender.address.clone(), Planned::new(facts, draw)));
    }
    pages
}

fn draw(facts: &Facts) -> Result<String, String> {
    let stage = facts.stage;
    let contender = facts.contenders.iter().find(|c| c.id == facts.team);
    let contender = contender.ok_or("the team isn't a contender")?;
    let request = Request {
        data: facts.shared.0.data.clone(),
        team: facts.team.clone(),
        assumed: vec![],
        forecast: facts.shared.forecast()?,
    };
    let contents = match clinching_team::draw(&request)? {
        Answer::Html(html) => html,
        Answer::Refused(refusal) => return Err(refusal),
    };

    let (layout, options) = frame(stage, facts.phase, contender, &facts.contenders);
    let address = &contender.address;
    let matchday = format!("{}{CLINCHING}", stage.path());
    let data = format!("{}{DATA}", stage.path());
    let page = Page {
        layout,
        pickers: &facts.pickers,
        name: &contender.name,
        team: &facts.team,
        address,
        matchday: &matchday,
        data: &data,
        options,
        contents,
    };
    page.render().map_err(|error| error.to_string())
}

/// What a team's page has at any point in the season: the layout, and the contenders
/// for the picker, by name.
pub fn frame(
    stage: &Stage,
    phase: Phase,
    contender: &Contender,
    contenders: &[Contender],
) -> (Layout, Vec<TeamOption>) {
    let matchday = format!("{}{CLINCHING}", stage.path());
    let title = format!(
        "How {} can finish the {} season",
        contender.name, stage.season
    );
    let description = format!(
        "What {} needs from its remaining {} NWSL matches for the Shield, a home playoff game, and the playoffs, and where it can still finish.",
        contender.name, stage.season
    );
    let mut navigation = stage::navigation(stage, "/clinching/team", phase);
    for item in &mut navigation {
        item.section = item.path == matchday;
    }
    let layout = Layout::new(&contender.address, title, description).with_stage(
        stage.key(),
        phase,
        navigation,
    );
    let mut options: Vec<_> = contenders
        .iter()
        .map(|c| TeamOption {
            name: c.name.clone(),
            path: c.address.clone(),
            selected: c.id == contender.id,
        })
        .collect();
    options.sort_by(|a, b| a.name.cmp(&b.name));
    (layout, options)
}
