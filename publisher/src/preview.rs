//! Serves the site on a local address, for development. It answers as
//! Cloudflare would, from a build it keeps in memory. It never asks ASA for
//! anything and can't publish.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, Response, StatusCode, header};
use tokio::net::TcpListener;

use crate::build::snapshot::Snapshot;
use crate::build::{self, File, Input, LAST_FETCHED, NOT_FOUND, Site, redirects, rules};
use crate::catalog::Stage;
use crate::records::Folder;

/// Builds the site from a folder of these stages' records.
pub fn build(folder: &Folder, stages: &'static [Stage]) -> Result<Site, String> {
    draw(folder, &Input::read(folder, stages)?)
}

/// Builds the site as it was at an earlier point of the current season.
pub fn build_snapshot(
    folder: &Folder,
    stages: &'static [Stage],
    snapshot: Snapshot,
) -> Result<Site, String> {
    let mut input = Input::read(folder, stages)?;
    input.rewind(snapshot)?;
    draw(folder, &input)
}

fn draw(folder: &Folder, input: &Input) -> Result<Site, String> {
    let mut site = build::plan(input)?.draw()?;
    let last_fetched = build::last_fetched(&folder.checks()?, input);
    site.files.insert(LAST_FETCHED.into(), last_fetched);
    Ok(site)
}

/// Serves the site until the program is stopped.
pub fn serve(site: Site, port: u16) -> Result<(), String> {
    let site = Arc::new(site);
    let router = Router::new().fallback(move |request: Request<Body>| {
        let site = Arc::clone(&site);
        async move { answer(&site, request.method(), request.uri().path()) }
    });
    let serve = async {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = TcpListener::bind(address).await?;
        println!("Serving the site at http://{}", listener.local_addr()?);
        axum::serve(listener, router).await
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .and_then(|runtime| runtime.block_on(serve))
        .map_err(|error| format!("serve on port {port}: {error}"))
}

fn answer(site: &Site, method: &Method, path: &str) -> Response<Body> {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return respond(StatusCode::METHOD_NOT_ALLOWED, &[], Vec::new());
    }
    // Cloudflare gives an address without its slash or ".html".
    let plain = path.strip_suffix('/').unwrap_or(path);
    let plain = plain.strip_suffix(".html").unwrap_or(plain);
    // An exact one comes before a wildcard, with or without the slash.
    let redirect = site.redirects.get(path);
    if let Some(redirect) = redirect.or_else(|| redirects::find(&site.redirects, plain)) {
        let status = StatusCode::from_u16(redirect.status.code()).expect("it is a status");
        return respond(status, &[("Location", &redirect.to)], Vec::new());
    }
    if path != NOT_FOUND
        && let Some(file) = site.files.get(path)
    {
        return serve_file(StatusCode::OK, file);
    }
    if plain != path && site.files.contains_key(plain) {
        let location = [("Location", plain)];
        return respond(StatusCode::TEMPORARY_REDIRECT, &location, Vec::new());
    }
    match site.files.get(NOT_FOUND) {
        Some(file) => serve_file(StatusCode::NOT_FOUND, file),
        None => respond(StatusCode::NOT_FOUND, &[], Vec::new()),
    }
}

fn serve_file(status: StatusCode, file: &File) -> Response<Body> {
    let mut headers = rules::headers(file);
    headers.push((header::CONTENT_TYPE.as_str(), file.kind.content_type()));
    respond(status, &headers, file.body.clone())
}

fn respond(status: StatusCode, headers: &[(&str, &str)], body: Vec<u8>) -> Response<Body> {
    let mut response = Response::builder().status(status);
    for (name, value) in headers {
        response = response.header(*name, *value);
    }
    response
        .body(Body::from(body))
        .expect("the site's headers are valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::redirects::{Redirect, Status};
    use crate::build::{Cache, Kind};

    #[test]
    fn answers_as_cloudflare_would() {
        let page = |body: &str| File {
            kind: Kind::Html,
            cache: Cache::Check,
            body: body.into(),
        };
        let site = Site {
            files: [
                (NOT_FOUND.to_owned(), page("missing")),
                ("/explore".to_owned(), page("explore")),
            ]
            .into(),
            redirects: [
                ("/", Status::SeeOther),
                ("/seasons", Status::SeeOther),
                ("/tools/*", Status::Temporary),
                ("/tools/old", Status::SeeOther),
            ]
            .map(|(from, status)| {
                let to = "/explore".into();
                (from.into(), Redirect { to, status })
            })
            .into(),
        };
        let get = |path: &str| {
            let response = answer(&site, &Method::GET, path);
            let location = response.headers().get("Location");
            let location = location.map(|to| to.to_str().unwrap().to_owned());
            (response.status().as_u16(), location)
        };
        let to_explore = Some("/explore".to_owned());
        assert_eq!(get("/explore"), (200, None));
        assert_eq!(get("/explore/"), (307, to_explore.clone()));
        assert_eq!(get("/explore.html"), (307, to_explore.clone()));
        assert_eq!(get("/"), (303, to_explore.clone()));
        assert_eq!(get("/seasons"), (303, to_explore.clone()));
        assert_eq!(get("/seasons/"), (303, to_explore.clone()));
        assert_eq!(get("/tools/old"), (303, to_explore.clone()));
        assert_eq!(get("/tools/old/"), (303, to_explore.clone()));
        assert_eq!(get("/tools/new"), (307, to_explore.clone()));
        assert_eq!(get("/tools/new/"), (307, to_explore));
        assert_eq!(get("/tools/data/new"), (404, None));
        assert_eq!(get("/tools"), (404, None));
        // Addresses are matched exactly as written.
        assert_eq!(get("/Explore"), (404, None));
        assert_eq!(get("/nowhere"), (404, None));
        let post = answer(&site, &Method::POST, "/explore");
        assert_eq!(post.status().as_u16(), 405);
        let explore = answer(&site, &Method::GET, "/explore");
        assert_eq!(explore.headers()["X-Frame-Options"], "DENY");
    }
}
