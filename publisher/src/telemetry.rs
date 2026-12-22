//! Tells Honeycomb what a pass did, as one trace. The names are in the registry,
//! `telemetry/registry/publisher.yaml`.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::build::hex;

pub const URL: &str = "https://api.honeycomb.io";

/// Honeycomb keeps the traces in a dataset of this name.
const SERVICE: &str = "nwsl-publisher";

/// A report that is late is worth less than the next pass.
const TIMEOUT: Duration = Duration::from_secs(10);

/// What kind of failure it was, in the registry's words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// Another service didn't answer, or refused.
    Upstream,
    /// Another service's answer made no sense.
    Invalid,
    Other,
}

impl Problem {
    fn name(self) -> &'static str {
        match self {
            Self::Upstream => "upstream_failure",
            Self::Invalid => "invalid_data",
            Self::Other => "_OTHER",
        }
    }
}

/// A step of a pass, or all of it.
#[derive(Debug)]
pub struct Span {
    name: &'static str,
    started: Instant,
    took: Duration,
    values: Vec<(&'static str, Value)>,
    error: Option<(Problem, String)>,
}

impl Span {
    pub fn new(name: &'static str, started: Instant, took: Duration) -> Self {
        Self {
            name,
            started,
            took,
            values: Vec::new(),
            error: None,
        }
    }

    pub fn text(&mut self, name: &'static str, value: impl Into<String>) {
        self.values
            .push((name, json!({"stringValue": value.into()})));
    }

    pub fn count(&mut self, name: &'static str, value: usize) {
        // Whole numbers are strings in this format.
        let value = json!({"intValue": value.to_string()});
        self.values.push((name, value));
    }

    pub fn flag(&mut self, name: &'static str, value: bool) {
        self.values.push((name, json!({"boolValue": value})));
    }

    pub fn fail(&mut self, problem: Problem, message: impl Into<String>) {
        self.error = Some((problem, message.into()));
    }
}

/// What a pass has done so far.
pub struct Trace {
    /// Says which program this is.
    version: String,
    at: SystemTime,
    started: Instant,
    steps: Vec<Span>,
}

impl Trace {
    pub fn start(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            at: SystemTime::now(),
            started: Instant::now(),
            steps: Vec::new(),
        }
    }

    pub fn add(&mut self, step: Span) {
        self.steps.push(step);
    }

    /// Does a step, and adds it with how long it took and whether it failed.
    pub fn step<T>(
        &mut self,
        name: &'static str,
        problem: Problem,
        work: impl FnOnce(&mut Span) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut span = Span::new(name, Instant::now(), Duration::ZERO);
        let result = work(&mut span);
        span.took = span.started.elapsed();
        if let Err(error) = &result {
            span.fail(problem, error);
        }
        self.add(span);
        result
    }

    /// Ends the pass. The body is OTLP's JSON for one trace. An `error` is for the
    /// whole pass, which may have failed outside of any step.
    fn finish(self, error: Option<&str>) -> Value {
        let mut pass = Span::new("publisher.pass", self.started, self.started.elapsed());
        let failed = self.steps.iter().find_map(|step| step.error.as_ref());
        if let Some(message) = error {
            let problem = failed.map_or(Problem::Other, |(problem, _)| *problem);
            pass.fail(problem, message);
        }

        let since_1970 = self.at.duration_since(UNIX_EPOCH).unwrap_or_default();
        let id = |part: usize, length: usize| {
            let seed = format!("{} {} {part}", since_1970.as_nanos(), std::process::id());
            hex(&Sha256::digest(seed))[..length].to_owned()
        };
        let (trace, root) = (id(0, 32), id(1, 16));
        let spans: Vec<_> = std::iter::once((root.clone(), None, &pass))
            .chain(
                self.steps
                    .iter()
                    .enumerate()
                    .map(|(at, step)| (id(at + 2, 16), Some(&root), step)),
            )
            .map(|(span, parent, step)| {
                let start = since_1970 + step.started.saturating_duration_since(self.started);
                let mut attributes: Vec<_> = step
                    .values
                    .iter()
                    .map(|(name, value)| json!({"key": name, "value": value}))
                    .collect();
                let mut status = json!({});
                if let Some((problem, message)) = &step.error {
                    attributes.push(attribute("error.type", problem.name()));
                    status = json!({"code": 2, "message": message});
                }
                json!({
                    "traceId": trace,
                    "spanId": span,
                    "parentSpanId": parent.map_or("", String::as_str),
                    "name": step.name,
                    "kind": 1,
                    "startTimeUnixNano": start.as_nanos().to_string(),
                    "endTimeUnixNano": (start + step.took).as_nanos().to_string(),
                    "attributes": attributes,
                    "status": status,
                })
            })
            .collect();
        json!({"resourceSpans": [{
            "resource": {"attributes": [
                attribute("service.name", SERVICE),
                attribute("service.version", &self.version),
            ]},
            "scopeSpans": [{"scope": {"name": SERVICE}, "spans": spans}],
        }]})
    }
}

fn attribute(name: &str, value: &str) -> Value {
    json!({"key": name, "value": {"stringValue": value}})
}

/// Where to send traces.
pub struct Honeycomb {
    key: String,
    url: String,
    agent: ureq::Agent,
}

impl Honeycomb {
    pub fn new(key: &str) -> Self {
        Self {
            key: key.into(),
            url: URL.into(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(TIMEOUT))
                .http_status_as_error(false)
                // A request has a key, which must not go anywhere else.
                .max_redirects(0)
                .build()
                .into(),
        }
    }

    /// Sends traces to a stand-in.
    #[must_use]
    pub fn at(mut self, url: impl Into<String>) -> Self {
        self.url = url.into();
        self
    }

    /// Sends a pass, which failed if there is an `error`. It is tried once: the next
    /// pass has a report of its own.
    pub fn send(&self, trace: Trace, error: Option<&str>) -> Result<(), String> {
        let send = || -> Result<(u16, String), ureq::Error> {
            let mut response = self
                .agent
                .post(format!("{}/v1/traces", self.url))
                .header("x-honeycomb-team", &self.key)
                .header("Content-Type", "application/json")
                .send(trace.finish(error).to_string())?;
            let answer = response.body_mut().read_to_string()?;
            Ok((response.status().as_u16(), answer))
        };
        let (status, answer) = send().map_err(|error| format!("Honeycomb: {error}"))?;
        if status != 200 {
            return Err(format!("Honeycomb answered HTTP {status}"));
        }
        // It may take the request but not what is in it.
        let answer: Answer = serde_json::from_str(&answer).unwrap_or_default();
        match answer.partial.message {
            message if message.is_empty() => Ok(()),
            message => Err(format!("Honeycomb: {message}")),
        }
    }
}

#[derive(Deserialize, Default)]
struct Answer {
    #[serde(rename = "partialSuccess", default)]
    partial: Partial,
}

#[derive(Deserialize, Default)]
struct Partial {
    #[serde(rename = "errorMessage", default)]
    message: String,
}
