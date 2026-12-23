//! The Model evaluation page, `/model-evaluation`, from the results that
//! [`evaluate`](crate::evaluate) writes.

use std::collections::BTreeMap;
use std::io;

use askama::Template;
use nwsl_engine::forecast_models;
use serde::{Deserialize, Serialize};

use super::Page as Planned;
use super::layout::Layout;
use crate::evaluate::Entrant;

pub const ADDRESS: &str = "/model-evaluation";

const REPORT: &str = include_str!("../../../docs/model-evaluation-v1.json");

/// The groups of seasons that the chart shows.
const WINDOWS: [&str; 2] = ["development", "held_out"];

#[derive(Template)]
#[template(path = "model_evaluation.html")]
struct Page<'a> {
    layout: Layout,
    chart: String,
    models: &'a [Model],
}

#[derive(Deserialize)]
struct Report {
    status: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
    name: String,
    windows: BTreeMap<String, Window>,
}

#[derive(Deserialize)]
struct Window {
    /// By how much of the season had been played, such as `20-40%`, and one for
    /// all of it.
    stages: BTreeMap<String, Errors>,
}

#[derive(Deserialize)]
struct Errors {
    points_mae: Mean,
    position_mae: Mean,
}

#[derive(Deserialize)]
struct Mean {
    mean: f64,
}

/// What the chart's script reads.
#[derive(Serialize)]
struct Chart<'a> {
    baseline_id: &'static str,
    default_id: &'static str,
    models: Vec<ChartModel<'a>>,
}

#[derive(Serialize)]
struct ChartModel<'a> {
    id: &'a str,
    name: &'a str,
    windows: BTreeMap<&'static str, ChartWindow<'a>>,
}

#[derive(Serialize)]
struct ChartWindow<'a> {
    stages: Vec<ChartStage<'a>>,
}

#[derive(Serialize)]
struct ChartStage<'a> {
    label: &'a str,
    progress: f64,
    points_mae: f64,
    position_mae: f64,
}

pub fn page() -> Planned<'static> {
    // The results are compiled in, so only a new program changes them.
    Planned::new((), |()| {
        let report: Report = serde_json::from_str(REPORT).map_err(|e| e.to_string())?;
        if report.status != "complete" {
            return Err("the results are incomplete".into());
        }
        let layout = Layout::new(
            ADDRESS.into(),
            "NWSL forecast model evaluation".into(),
            "How closely each forecast model predicted the final NWSL regular-season table at different points in past seasons.".into(),
        );
        let page = Page {
            layout,
            chart: site_json(&chart(&report.models)),
            models: &report.models,
        };
        page.render().map_err(|error| error.to_string())
    })
}

fn chart(models: &[Model]) -> Chart<'_> {
    let models = models.iter().map(|model| {
        let windows = WINDOWS.into_iter().filter_map(|name| {
            let window = model.windows.get(name)?;
            let stages = window.stages.iter().filter_map(|(label, errors)| {
                Some(ChartStage {
                    label,
                    progress: progress(label)?,
                    points_mae: errors.points_mae.mean,
                    position_mae: errors.position_mae.mean,
                })
            });
            let mut stages: Vec<_> = stages.collect();
            stages.sort_by(|a, b| a.progress.total_cmp(&b.progress));
            Some((name, ChartWindow { stages }))
        });
        ChartModel {
            id: &model.id,
            name: &model.name,
            windows: windows.collect(),
        }
    });
    Chart {
        baseline_id: Entrant::StraightLine.id(),
        default_id: forecast_models::Model::DEFAULT.id(),
        models: models.collect(),
    }
}

/// The middle of a part of the season: 30 for `20-40%`.
fn progress(label: &str) -> Option<f64> {
    let (from, to) = label.strip_suffix('%')?.split_once('-')?;
    let (from, to): (u8, u8) = (from.parse().ok()?, to.parse().ok()?);
    Some(f64::midpoint(from.into(), to.into()))
}

/// JSON in the form that the site's data has always had, which is how the Go language
/// writes it. Another form would change those files for nothing.
pub(super) fn site_json(value: &impl Serialize) -> String {
    let mut body = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut body, SiteJson);
    value
        .serialize(&mut serializer)
        .expect("charts are plain data");
    String::from_utf8(body).expect("JSON is UTF-8")
}

struct SiteJson;

impl serde_json::ser::Formatter for SiteJson {
    /// Leaves the ".0" off a whole number.
    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
        write!(w, "{value}")
    }

    fn write_string_fragment<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let escaped = fragment
            .replace('&', "\\u0026")
            .replace('<', "\\u003c")
            .replace('>', "\\u003e");
        w.write_all(escaped.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_parts_of_the_season_have_a_place_on_the_chart() {
        assert_eq!(progress("20-40%"), Some(30.0));
        assert_eq!(progress("overall"), None);
    }

    #[test]
    fn json_can_go_in_html_and_whole_numbers_have_no_point() {
        assert_eq!(
            site_json(&("a <b> & \"c\"", 1.0, 0.25)),
            r#"["a \u003cb\u003e \u0026 \"c\"",1,0.25]"#
        );
    }
}
