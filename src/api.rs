use crate::network::{Event, Kind};
use serde_json::Value;
use std::collections::VecDeque;
use url::Url;

mod curl;

const MAX_ROWS: usize = 2500;
const LEGACY_START_TOLERANCE_MS: u64 = 5;

#[derive(Default)]
pub struct Requests {
    rows: VecDeque<Request>,
    cleared_ids: VecDeque<String>,
}

impl Requests {
    pub fn rows(&self) -> &VecDeque<Request> {
        &self.rows
    }

    pub fn clear(&mut self) {
        self.cleared_ids.extend(
            self.rows
                .iter()
                .filter(|request| request.pending())
                .filter_map(|request| request.capture_id().map(str::to_owned)),
        );
        let excess = self.cleared_ids.len().saturating_sub(MAX_ROWS);
        self.cleared_ids.drain(..excess);
        self.rows.clear();
    }

    pub fn push(&mut self, id: u64, event: Event) {
        if event.kind != Kind::Api {
            return;
        }
        if event.label != "HTTP Request" {
            if let Some(key) = capture_id(&event)
                && let Some(index) = self.cleared_ids.iter().position(|id| id == key)
            {
                self.cleared_ids.remove(index);
                return;
            }
            if let Some(index) = self.find_request(&event) {
                self.rows[index].finish(event);
                return;
            }
        }
        self.rows.push_back(Request::new(id, event));
        if self.rows.len() > MAX_ROWS {
            self.rows.pop_front();
        }
    }

    fn find_request(&self, event: &Event) -> Option<usize> {
        if let Some(key) = capture_id(event) {
            return self
                .rows
                .iter()
                .rposition(|request| request.capture_id() == Some(key));
        }
        let snapshot = event.body.get("request")?.as_object()?;
        let start = timestamp_ms(&event.time)
            .zip(event.body["durationMs"].as_u64())
            .and_then(|(end, duration)| end.checked_sub(duration));
        let mut candidates = self.rows.iter().enumerate().filter(|(_, request)| {
            request.pending()
                && request.capture_id().is_none()
                && request.request_fields().and_then(Value::as_object) == Some(snapshot)
                && start
                    .zip(request.start_ms)
                    .is_none_or(|(estimate, logged)| {
                        estimate.abs_diff(logged) <= LEGACY_START_TOLERANCE_MS
                    })
        });
        let (index, _) = candidates.next()?;
        candidates.next().is_none().then_some(index)
    }
}

pub struct Request {
    pub id: u64,
    initial: Option<Event>,
    completion: Option<Event>,
    method: String,
    url: String,
    domain: String,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
}

impl Request {
    fn new(id: u64, event: Event) -> Self {
        let method = event.body["method"].as_str().unwrap_or_default().to_owned();
        let url = event.body["url"].as_str().unwrap_or_default().to_owned();
        let parsed = Url::parse(&url).ok();
        let domain = parsed
            .as_ref()
            .and_then(Url::host_str)
            .unwrap_or_default()
            .to_owned();
        let mut request = Self {
            id,
            initial: None,
            completion: None,
            method,
            url,
            domain,
            start_ms: None,
            end_ms: None,
        };
        if event.label == "HTTP Request" {
            request.start_ms = timestamp_ms(&event.time);
            request.initial = Some(event);
        } else {
            request.finish(event);
        }
        request
    }

    fn finish(&mut self, event: Event) {
        self.end_ms = timestamp_ms(&event.time);
        if self.start_ms.is_none() {
            self.start_ms = self
                .end_ms
                .zip(event.body["durationMs"].as_u64())
                .and_then(|(end, duration)| end.checked_sub(duration));
        }
        self.completion = Some(event);
    }

    fn capture_id(&self) -> Option<&str> {
        self.initial
            .as_ref()
            .or(self.completion.as_ref())
            .and_then(capture_id)
    }

    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn method(&self) -> &str {
        &self.method
    }
    pub fn domain(&self) -> &str {
        &self.domain
    }
    pub fn start_ms(&self) -> Option<u64> {
        self.start_ms
    }
    pub fn end_ms(&self) -> Option<u64> {
        self.end_ms
    }
    pub fn pending(&self) -> bool {
        self.completion.is_none()
    }

    pub fn failed(&self) -> bool {
        self.completion
            .as_ref()
            .is_some_and(|event| event.label == "HTTP Error")
            || self.status().is_some_and(|status| status >= 400)
    }

    pub fn status(&self) -> Option<u64> {
        self.completion.as_ref()?.body["statusCode"].as_u64()
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.completion.as_ref()?.body["durationMs"].as_u64()
    }

    pub fn started_at(&self) -> Option<&str> {
        self.initial.as_ref().map(|event| event.time.as_str())
    }

    pub fn finished_at(&self) -> Option<&str> {
        self.completion.as_ref().map(|event| event.time.as_str())
    }

    pub fn request_fields(&self) -> Option<&Value> {
        self.initial
            .as_ref()
            .map(|event| &event.body)
            .or_else(|| self.completion.as_ref()?.body.get("request"))
    }

    pub fn request_body(&self) -> Option<&Value> {
        let body = match self.request_snapshot() {
            Some(snapshot) => snapshot.get("body")?,
            None => self.request_fields()?,
        };
        (!body.is_null()).then_some(body)
    }

    pub fn request_headers(&self) -> Option<&Value> {
        self.request_snapshot()?.get("headers")
    }

    fn request_snapshot(&self) -> Option<&Value> {
        self.request_fields().filter(|fields| {
            self.initial.is_some()
                || (fields.get("method").is_some() && fields.get("url").is_some())
        })
    }

    pub fn response_headers(&self) -> Option<&Value> {
        self.completion.as_ref()?.body.get("headers")
    }

    pub fn response_body(&self) -> Option<&Value> {
        self.completion.as_ref()?.body.get("response")
    }

    pub fn error(&self) -> Option<&str> {
        let body = &self.completion.as_ref()?.body;
        body["message"].as_str().or_else(|| body["type"].as_str())
    }

    pub fn response_bytes(&self) -> Option<u64> {
        let headers = self.response_headers()?.as_object()?;
        let (_, value) = headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))?;
        let value = match value.as_array() {
            Some(values) if values.len() == 1 => &values[0],
            Some(_) => return None,
            None => value,
        };
        value
            .as_u64()
            .or_else(|| value.as_str()?.trim().parse().ok())
    }
}

fn capture_id(event: &Event) -> Option<&str> {
    event.body["requestId"].as_str().filter(|id| !id.is_empty())
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    All,
    Pending,
    Failed,
}

impl StatusFilter {
    pub fn matches(self, request: &Request) -> bool {
        match self {
            Self::All => true,
            Self::Pending => request.pending(),
            Self::Failed => request.failed(),
        }
    }
}

pub struct Filter(Vec<Term>);

enum Term {
    Text(String),
    Method(String),
    Domain(String),
    Status(String),
}

impl Filter {
    pub fn parse(query: &str) -> Self {
        Self(
            query
                .split_whitespace()
                .map(|word| {
                    let value = word.to_ascii_lowercase();
                    match value.split_once(':') {
                        Some(("method", method)) if !method.is_empty() => {
                            Term::Method(method.into())
                        }
                        Some(("domain", domain)) if !domain.is_empty() => {
                            Term::Domain(domain.into())
                        }
                        Some(("status", status)) if !status.is_empty() => {
                            Term::Status(status.into())
                        }
                        _ => Term::Text(value),
                    }
                })
                .collect(),
        )
    }

    pub fn matches(&self, request: &Request) -> bool {
        self.0.iter().all(|term| match term {
            Term::Text(text) => {
                request.url().to_ascii_lowercase().contains(text)
                    || request.method().eq_ignore_ascii_case(text)
                    || request
                        .status()
                        .is_some_and(|status| status.to_string() == *text)
            }
            Term::Method(method) => request.method().eq_ignore_ascii_case(method),
            Term::Domain(domain) => request.domain().to_ascii_lowercase().contains(domain),
            Term::Status(value) => match value.as_str() {
                "pending" => request.pending(),
                "failed" => request.failed(),
                pattern => request.status().is_some_and(|status| {
                    if let Some(class) = pattern.strip_suffix("xx") {
                        class.parse::<u64>() == Ok(status / 100) && class.len() == 1
                    } else {
                        pattern.parse::<u64>() == Ok(status)
                    }
                }),
            },
        })
    }
}

fn timestamp_ms(value: &str) -> Option<u64> {
    let (date, time) = value.split_once([' ', 'T'])?;
    let mut date = date.split('-');
    let year = date.next()?.parse::<u64>().ok()?.checked_sub(1)?;
    if year >= 9999 {
        return None;
    }
    let month = date.next()?.parse::<usize>().ok()?;
    let day = date.next()?.parse::<u64>().ok()?;
    let month_start =
        *[0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334].get(month.checked_sub(1)?)?;
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let leap_day = u64::from(month > 2 && leap(year + 1));
    let days = year.checked_mul(365)? + year / 4 - year / 100
        + year / 400
        + month_start
        + leap_day
        + day.checked_sub(1)?;
    let time = time.trim_end_matches('Z');
    let (hms, fraction) = time.split_once('.').unwrap_or((time, ""));
    let mut hms = hms.split(':');
    let hour = hms.next()?.parse::<u64>().ok()?;
    let minute = hms.next()?.parse::<u64>().ok()?;
    let second = hms.next()?.parse::<u64>().ok()?;
    if day > 31
        || hour >= 24
        || minute >= 60
        || second >= 60
        || date.next().is_some()
        || hms.next().is_some()
    {
        return None;
    }
    let millis = fraction
        .bytes()
        .chain([b'0'; 3])
        .take(3)
        .try_fold(0, |millis, byte| {
            byte.is_ascii_digit()
                .then(|| millis * 10 + u64::from(byte - b'0'))
        })?;
    days.checked_mul(86_400_000)?
        .checked_add((hour * 3600 + minute * 60 + second) * 1000 + millis)
}
