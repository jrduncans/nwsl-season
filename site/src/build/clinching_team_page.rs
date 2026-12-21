//! The clinching page of each team that can still make the playoffs, such as
//! `/seasons/2026/regular-season/clinching/gotham-fc`, once the matches left are
//! few enough to answer for the rest of the season, and the data file that they
//! and the browser share, `clinching/data/team.json`.
//!
//! The season engine draws each page's contents from that file
//! ([`clinching_team`]), as Go's `clinchingTeam` does, and the browser draws them
//! again from the same file when a visitor assumes results.

use std::cell::OnceCell;
use std::rc::Rc;

use askama::Template;
use nwsl_engine::clinching_team::{self, Answer, Request};
use nwsl_engine::forecast::Forecast;
use serde::{Serialize, Serializer};

use super::clinching_data::Data;
use super::evaluation::go_json;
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
struct Facts<'a> {
    #[serde(skip)]
    stage: &'static Stage,
    phase: Phase,
    pickers: Pickers,
    team: String,
    contenders: Vec<Contender>,
    shared: Shared<'a>,
}

/// The data that every team's page shares, and what the engine makes of it, worked
/// out for the first page that is drawn. The data decides the rest, so it's the
/// only fact.
#[derive(Clone)]
struct Shared<'a>(Rc<SharedData<'a>>);

struct SharedData<'a> {
    data: Data<'a>,
    engine: OnceCell<Result<(clinching_team::Data, Option<Forecast>), String>>,
}

impl Serialize for Shared<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.data.serialize(serializer)
    }
}

impl Shared<'_> {
    /// The data as the engine reads it, and the chances with no result assumed,
    /// which Go takes from its cache of the same simulation.
    fn engine(&self) -> Result<&(clinching_team::Data, Option<Forecast>), String> {
        let worked_out = self.0.engine.get_or_init(|| {
            let data = self.0.data.for_engine()?;
            let forecast = data.baseline_forecast()?;
            Ok((data, forecast))
        });
        worked_out.as_ref().map_err(Clone::clone)
    }
}

/// Plans each contender's page, and `team.json`. `data` has the default model's
/// forecast.
pub fn pages<'a>(
    stage: &'static Stage,
    phase: Phase,
    input: &Input,
    data: Data<'a>,
    contenders: &[Contender],
) -> Vec<(String, Planned<'a>)> {
    let shared = Shared(Rc::new(SharedData {
        data,
        engine: OnceCell::new(),
    }));
    let mut pages = vec![(
        format!("{}{DATA}", stage.path()),
        Planned::data(shared.clone(), |shared| Ok(go_json(&shared.0.data))),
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
    let (data, forecast) = facts.shared.engine()?;
    let request = Request {
        data: data.clone(),
        team: facts.team.clone(),
        assumed: vec![],
        forecast: forecast.clone(),
        omit_forecast: false,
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

/// What a team's page has at any point in the season, as in Go's
/// `openClinchingTeam`: the layout, and the contenders for the picker, by name.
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
    let layout = Layout::new(contender.address.clone(), title, description).with_stage(
        stage.key(),
        phase,
        navigation,
    );
    let mut options: Vec<_> = contenders
        .iter()
        .map(|c| TeamOption {
            name: c.name.clone(),
            path: layout.link(&c.address),
            selected: c.id == contender.id,
        })
        .collect();
    options.sort_by(|a, b| a.name.cmp(&b.name));
    (layout, options)
}
