//! Scripts, styles and images. The minified scripts, stylesheet, and Chart.js
//! bundle (`mise run build-assets`) and the season engine (`mise run build-engine`)
//! are built beside `static`, so the site can't be compiled before both are.

use super::{Cache, File, Kind};
use crate::hash::fingerprint;

struct Static {
    name: &'static str,
    kind: Kind,
    body: &'static [u8],
}

macro_rules! static_file {
    ($name:literal) => {
        include_bytes!(concat!("../../static/", $name))
    };
}

macro_rules! dist_file {
    ($name:literal) => {
        include_bytes!(concat!("../../dist/", $name))
    };
}

const STATICS: &[Static] = &[
    Static {
        name: "site.css",
        kind: Kind::Css,
        body: dist_file!("site.css"),
    },
    Static {
        name: "menu.js",
        kind: Kind::Script,
        body: dist_file!("menu.js"),
    },
    Static {
        name: "standings.js",
        kind: Kind::Script,
        body: dist_file!("standings.js"),
    },
    Static {
        name: "last-fetched.js",
        kind: Kind::Script,
        body: dist_file!("last-fetched.js"),
    },
    Static {
        name: "scenario-worker.js",
        kind: Kind::Script,
        body: dist_file!("scenario-worker.js"),
    },
    Static {
        name: "explore.js",
        kind: Kind::Script,
        body: dist_file!("explore.js"),
    },
    Static {
        name: "explore-start.js",
        kind: Kind::Script,
        body: dist_file!("explore-start.js"),
    },
    Static {
        name: "explore-geometry.js",
        kind: Kind::Script,
        body: dist_file!("explore-geometry.js"),
    },
    Static {
        name: "explore-margins.js",
        kind: Kind::Script,
        body: dist_file!("explore-margins.js"),
    },
    Static {
        name: "engine.wasm",
        kind: Kind::Wasm,
        body: include_bytes!("../../engine.wasm"),
    },
    Static {
        name: "model-evaluation.js",
        kind: Kind::Script,
        body: dist_file!("model-evaluation.js"),
    },
    Static {
        name: "chart.js",
        kind: Kind::Script,
        body: dist_file!("chart.js"),
    },
    Static {
        name: "favicon.svg",
        kind: Kind::Svg,
        body: static_file!("favicon.svg"),
    },
    Static {
        name: "apple-touch-icon.png",
        kind: Kind::Png,
        body: static_file!("apple-touch-icon.png"),
    },
    Static {
        name: "share.png",
        kind: Kind::SharedPng,
        body: static_file!("share.png"),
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
    let touch_icon = static_file!("apple-touch-icon.png");
    let icons: [(&str, Kind, &[u8]); 3] = [
        ("/favicon.ico", Kind::Icon, static_file!("favicon.ico")),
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
