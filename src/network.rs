use serde_json::Value;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

const READ_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Api,
    Socket,
}

pub struct Event {
    pub time: String,
    pub label: String,
    pub kind: Kind,
    pub body: Value,
}

impl Event {
    pub fn parse(line: &str) -> Option<Self> {
        let (time, rest) = line.split_once(": [")?;
        let (label, raw) = rest.split_once("] ")?;
        let kind = match label {
            "HTTP Request" | "HTTP Response" | "HTTP Error" => Kind::Api,
            _ if label.ends_with(" up") || label.ends_with(" down") => Kind::Socket,
            _ => return None,
        };
        let mut body: Value = serde_json::from_str(raw).ok()?;
        if kind == Kind::Socket
            && let Some(payload) = body.get_mut("payload")
        {
            expand_json(payload);
        }
        Some(Self {
            kind,
            time: time.to_owned(),
            label: label.to_owned(),
            body,
        })
    }

    pub fn headline(&self) -> String {
        let text = |key| self.body[key].as_str().unwrap_or_default();
        match self.kind {
            Kind::Api => {
                let status = self.body["statusCode"]
                    .as_u64()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| {
                        if self.label == "HTTP Error" {
                            "Error".into()
                        } else {
                            "Request".into()
                        }
                    });
                let duration = self.body["durationMs"]
                    .as_u64()
                    .map(|ms| format!("  {ms} ms"))
                    .unwrap_or_default();
                format!("{status}{duration}   {} {}", text("method"), text("url"))
            }
            Kind::Socket => {
                let payload = &self.body["payload"];
                let operation = ["msgType", "event"]
                    .iter()
                    .find_map(|key| payload[*key].as_str())
                    .unwrap_or_default();
                format!("{}   {}   {operation}", self.label, text("channel"))
            }
        }
    }
}

fn expand_json(value: &mut Value) {
    if let Some(decoded @ (Value::Object(_) | Value::Array(_))) = value
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    {
        *value = decoded;
    }
    match value {
        Value::Object(fields) => fields.values_mut().for_each(expand_json),
        Value::Array(items) => items.iter_mut().for_each(expand_json),
        _ => {}
    }
}

pub struct Tail {
    path: PathBuf,
    inode: Option<(u64, u64)>,
    initialized: bool,
    offset: u64,
    pending: Vec<u8>,
    last_line: Vec<u8>,
    align: bool,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            inode: None,
            initialized: false,
            offset: 0,
            pending: Vec::new(),
            last_line: Vec::new(),
            align: false,
        }
    }

    pub fn retarget(&mut self, path: PathBuf) {
        self.path = path;
    }

    pub fn from_start(path: PathBuf) -> Self {
        let mut tail = Self::new(path);
        tail.initialized = true;
        tail
    }

    pub fn poll(&mut self) -> io::Result<Vec<Event>> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                self.initialized = true;
                return Ok(Vec::new());
            }
            Err(err) => return Err(err),
        };
        let meta = file.metadata()?;
        let identity = (meta.dev(), meta.ino());
        let rotated =
            self.inode.is_some() && (self.inode != Some(identity) || meta.len() < self.offset);
        self.inode = Some(identity);
        if !self.initialized {
            self.initialized = true;
            self.offset = meta.len();
            let start = self.offset.saturating_sub(READ_LIMIT);
            file.seek(SeekFrom::Start(start))?;
            let mut baseline = Vec::new();
            file.take(self.offset - start).read_to_end(&mut baseline)?;
            if let Some(end) = baseline.iter().rposition(|&byte| byte == b'\n') {
                self.last_line = baseline[..end]
                    .rsplit(|&byte| byte == b'\n')
                    .next()
                    .unwrap_or_default()
                    .to_vec();
            }
            self.align = self.offset != 0 && !baseline.ends_with(b"\n");
            return Ok(Vec::new());
        }
        if rotated {
            self.offset = meta.len().saturating_sub(READ_LIMIT);
            self.align = self.offset != 0;
            self.pending.clear();
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut appended = Vec::new();
        file.take(READ_LIMIT).read_to_end(&mut appended)?;
        self.offset += appended.len() as u64;
        self.pending.extend(appended);
        let Some(end) = self.pending.iter().rposition(|&byte| byte == b'\n') else {
            if self.pending.len() > READ_LIMIT as usize {
                self.pending.clear();
                self.align = true;
            }
            return Ok(Vec::new());
        };
        let mut lines: Vec<_> = self.pending[..end].split(|&byte| byte == b'\n').collect();
        if std::mem::take(&mut self.align) {
            lines.remove(0);
        }
        if rotated
            && !self.last_line.is_empty()
            && let Some(overlap) = lines.iter().rposition(|line| *line == self.last_line)
        {
            lines.drain(..=overlap);
        }
        let mut events = Vec::new();
        for line in lines {
            if let Some(event) = std::str::from_utf8(line).ok().and_then(Event::parse) {
                self.last_line.clear();
                self.last_line.extend(line);
                events.push(event);
            }
        }
        self.pending.drain(..=end);
        Ok(events)
    }
}

/// Resolves the container again after each install because CoreSimulator can move it.
pub struct SimulatorCapture {
    device: String,
    bundle: String,
    tail: Option<Tail>,
    next_lookup: std::time::Instant,
    pub container_error: Option<String>,
}

impl SimulatorCapture {
    pub fn new(device: String, bundle: String) -> Self {
        let result = crate::simulator::network_log(&device, &bundle);
        let (mut tail, mut container_error) = match result {
            Ok(path) => (Some(Tail::new(path)), None),
            Err(error) => (None, Some(error.to_string())),
        };
        if let Some(tail) = &mut tail
            && let Err(error) = tail.poll()
        {
            container_error = Some(error.to_string());
        }
        Self {
            device,
            bundle,
            tail,
            container_error,
            next_lookup: std::time::Instant::now(),
        }
    }

    pub fn poll(&mut self) -> io::Result<Vec<Event>> {
        let now = std::time::Instant::now();
        if now >= self.next_lookup {
            self.next_lookup = now + std::time::Duration::from_secs(2);
            match crate::simulator::network_log(&self.device, &self.bundle) {
                Ok(path) => {
                    self.container_error = None;
                    match &mut self.tail {
                        Some(tail) => tail.retarget(path),
                        None => self.tail = Some(Tail::from_start(path)),
                    }
                }
                Err(error) => self.container_error = Some(error.to_string()),
            }
        }
        match &mut self.tail {
            Some(tail) => tail.poll(),
            None => Ok(Vec::new()),
        }
    }
}
