//! Scripts, styles and images. Until the switch they come from the Go server's
//! folder, so there is one copy to edit. The season engine that browsers run is
//! built (`mise run engine-build`) into the Go server's folder too, so the site
//! can't be compiled before it is.

use super::{Cache, File, Kind, fingerprint};

struct Static {
    name: &'static str,
    kind: Kind,
    body: &'static [u8],
}

macro_rules! go_static {
    ($name:literal) => {
        include_bytes!(concat!("../../../internal/app/static/", $name))
    };
}

const STATICS: &[Static] = &[
    Static {
        name: "site.css",
        kind: Kind::Css,
        body: go_static!("site.css"),
    },
    Static {
        name: "standings.js",
        kind: Kind::Script,
        body: go_static!("standings.js"),
    },
    Static {
        name: "last-fetched.js",
        kind: Kind::Script,
        body: go_static!("last-fetched.js"),
    },
    Static {
        name: "scenario-worker.js",
        kind: Kind::Script,
        body: go_static!("scenario-worker.js"),
    },
    Static {
        name: "explore.js",
        kind: Kind::Script,
        body: go_static!("explore.js"),
    },
    Static {
        name: "explore-start.js",
        kind: Kind::Script,
        body: go_static!("explore-start.js"),
    },
    Static {
        name: "explore-geometry.js",
        kind: Kind::Script,
        body: go_static!("explore-geometry.js"),
    },
    Static {
        name: "explore-margins.js",
        kind: Kind::Script,
        body: go_static!("explore-margins.js"),
    },
    Static {
        name: "engine.wasm",
        kind: Kind::Wasm,
        body: include_bytes!("../../../internal/engine/engine.wasm"),
    },
    Static {
        name: "model-evaluation.js",
        kind: Kind::Script,
        body: go_static!("model-evaluation.js"),
    },
    Static {
        name: "vendor/chart.js-4.5.1/chart.umd.min.js",
        kind: Kind::Script,
        body: go_static!("vendor/chart.js-4.5.1/chart.umd.min.js"),
    },
    Static {
        name: "vendor/chartjs-plugin-datalabels-2.2.0/chartjs-plugin-datalabels.min.js",
        kind: Kind::Script,
        body: go_static!("vendor/chartjs-plugin-datalabels-2.2.0/chartjs-plugin-datalabels.min.js"),
    },
    Static {
        name: "favicon.svg",
        kind: Kind::Svg,
        body: go_static!("favicon.svg"),
    },
    Static {
        name: "apple-touch-icon.png",
        kind: Kind::Png,
        body: go_static!("apple-touch-icon.png"),
    },
    Static {
        name: "share.png",
        kind: Kind::SharedPng,
        body: go_static!("share.png"),
    },
];

/// The address of a script, style or image. It changes with the contents.
pub fn address(name: &str) -> String {
    let file = STATICS.iter().find(|file| file.name == name);
    let file = file.expect("templates name files that exist");
    let (stem, extension) = name.rsplit_once('.').expect("every name has an ending");
    format!("/static/{stem}.{}.{extension}", fingerprint(file.body))
}

pub fn files() -> Vec<(String, File)> {
    let mut files: Vec<_> = STATICS
        .iter()
        .map(|file| {
            let contents = File {
                kind: file.kind,
                cache: Cache::Forever,
                body: file.body.to_vec(),
            };
            (address(file.name), contents)
        })
        .collect();
    // Browsers ask for these without being told to.
    let touch_icon = go_static!("apple-touch-icon.png");
    let icons: [(&str, Kind, &[u8]); 3] = [
        ("/favicon.ico", Kind::Icon, go_static!("favicon.ico")),
        ("/apple-touch-icon.png", Kind::Png, touch_icon),
        ("/apple-touch-icon-precomposed.png", Kind::Png, touch_icon),
    ];
    files.extend(icons.map(|(address, kind, body)| {
        let file = File {
            kind,
            cache: Cache::Day,
            body: body.to_vec(),
        };
        (address.to_owned(), file)
    }));
    files
}
