use crate::network::{Event, Kind};
use regex::{Regex, RegexBuilder};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Connection {
    pub transport: String,
    pub endpoint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Sent,
    Received,
}

impl Direction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sent => "Sent",
            Self::Received => "Received",
        }
    }
}

pub struct Message {
    pub id: u64,
    pub connection: Connection,
    pub direction: Direction,
    pub time: String,
    pub channel: String,
    pub operation: String,
    payload: Option<String>,
    payload_is_json: bool,
}

impl Message {
    pub fn parse(id: u64, event: Event) -> Option<Self> {
        if event.kind != Kind::Socket {
            return None;
        }
        let (transport, direction) = event.label.rsplit_once(' ')?;
        let direction = match direction {
            "up" => Direction::Sent,
            "down" => Direction::Received,
            _ => return None,
        };
        let body = event.body.as_object()?;
        let endpoint = body
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_owned);
        let payload = body.get("payload");
        let operation = payload
            .and_then(|value| {
                ["event", "msgType", "msg_type"]
                    .iter()
                    .find_map(|key| value.get(*key).and_then(Value::as_str))
            })
            .unwrap_or_default();
        let channel = body
            .get("channel")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Some(Self {
            id,
            connection: Connection {
                transport: transport.to_owned(),
                endpoint,
            },
            direction,
            time: event.time,
            channel: channel.to_owned(),
            operation: operation.to_owned(),
            payload: payload.map(|value| {
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned)
            }),
            payload_is_json: payload.is_some_and(|value| !value.is_string()),
        })
    }

    pub fn time_of_day(&self) -> &str {
        self.time
            .split_once([' ', 'T'])
            .map_or(&self.time, |(_, time)| time)
    }

    pub fn payload(&self) -> Option<&str> {
        self.payload.as_deref()
    }

    pub fn logged_bytes(&self) -> Option<usize> {
        self.payload().map(str::len)
    }

    pub fn pretty_payload(&self) -> Option<String> {
        let payload = self.payload()?;
        if self.payload_is_json
            && let Ok(value) = serde_json::from_str::<Value>(payload)
            && let Ok(pretty) = serde_json::to_string_pretty(&value)
        {
            return Some(pretty);
        }
        Some(payload.to_owned())
    }
}

#[derive(Default)]
pub struct MessageFilter(Option<Regex>);

impl MessageFilter {
    pub fn compile(expression: &str) -> Result<Self, regex::Error> {
        if expression.is_empty() {
            return Ok(Self::default());
        }
        RegexBuilder::new(expression)
            .case_insensitive(true)
            .size_limit(2 * 1024 * 1024)
            .build()
            .map(|regex| Self(Some(regex)))
    }

    pub fn matches(&self, message: &Message, direction: Option<Direction>) -> bool {
        direction.is_none_or(|direction| message.direction == direction)
            && self.0.as_ref().is_none_or(|regex| {
                regex.is_match(&message.channel)
                    || regex.is_match(&message.operation)
                    || message
                        .payload()
                        .is_some_and(|payload| regex.is_match(payload))
            })
    }
}
