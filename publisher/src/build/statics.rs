//! Scripts, styles and images. The minified scripts, stylesheet, and Chart.js
//! bundle (`mise run build-assets`) and the season engine (`mise run build-engine`)
//! are built beside `static`, so the site can't be compiled before both are.

use std::collections::BTreeMap;
use std::sync::LazyLock;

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
        name: "share.js",
        kind: Kind::Script,
        body: dist_file!("share.js"),
    },
    Static {
        name: "explore-start.js",
        kind: Kind::Script,
        body: dist_file!("explore-start.js"),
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

macro_rules! logos {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_bytes!(concat!("../../static/logos/", $id, ".png")))),*]
    };
}

/// Club logos, by the team's ID at ASA. They are copies of ASA's, because a browser can't
/// make an image of a page that has another site's images in it.
const LOGOS: &[(&str, &[u8])] = logos![
    "2lqRn34qr0",
    "315VnJ759x",
    "4JMAk47qKg",
    "4wM4Ezg5jB",
    "4wM4rZdqjB",
    "7VqG1lYMvW",
    "7vQ7BBzqD1",
    "KPqjw8PQ6v",
    "Pk5LeeNqOW",
    "XVqKeVKM01",
    "aDQ0lzvQEv",
    "eV5D2w9QKn",
    "eV5DR6YQKn",
    "kRQa8JOqKZ",
    "kRQaWa15KZ",
    "odMX2OJqYL",
    "raMyrr25d2",
    "xW5pwDBMg1",
    "zeQZeazqKw",
];

static LOGO_ADDRESSES: LazyLock<BTreeMap<&str, String>> = LazyLock::new(|| {
    let address = |(id, body): &(&'static str, &[u8])| {
        (*id, format!("/static/logos/{id}.{}.png", fingerprint(body)))
    };
    LOGOS.iter().map(address).collect()
});

/// The address of a club's logo, if the site has it.
pub fn logo(team: &str) -> Option<&'static str> {
    LOGO_ADDRESSES.get(team).map(String::as_str)
}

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
    files.extend(LOGOS.iter().map(|(id, body)| {
        let file = File {
            kind: Kind::Png,
            cache: Cache::Forever,
            body: body.to_vec(),
        };
        (LOGO_ADDRESSES[id].clone(), file)
    }));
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
