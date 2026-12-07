use crate::dap::{Adapter, Incoming};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub type Breakpoints = BTreeMap<PathBuf, BTreeSet<usize>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Launching,
    Running,
    Paused,
    Stopping,
    Ended,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Preparing debugger",
            Self::Launching => "Building & launching",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Stopping => "Stopping",
            Self::Ended => "Ended",
        }
    }
}

pub struct Launch {
    pub project: PathBuf,
    pub flutter: PathBuf,
    pub program: PathBuf,
    pub device: String,
    pub capture_socket: bool,
    pub application_binary: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Inspection {
    Stack,
    Scopes,
    Variables(i64),
}

pub struct Session {
    adapter: Adapter,
    launch: Launch,
    configured: bool,
    supports_terminate: bool,
    pub status: Status,
    pub output: VecDeque<String>,
    pub threads: BTreeMap<i64, String>,
    pub active_thread: Option<i64>,
    pub frames: Vec<Value>,
    pub frame: Option<i64>,
    pub scopes: Vec<Value>,
    pub values: HashMap<i64, Vec<Value>>,
    pub notice: String,
    pub focus_frame: Option<Value>,
    pub verified: BTreeMap<PathBuf, BTreeMap<usize, bool>>,
    inspections: HashMap<u64, (u64, Inspection)>,
    breakpoint_requests: HashMap<u64, (PathBuf, BTreeSet<usize>)>,
    latest_breakpoint_request: HashMap<PathBuf, u64>,
    generation: u64,
    stopping: Option<Instant>,
    app_started: bool,
    startup_breakpoints: BTreeSet<u64>,
}

impl Session {
    pub fn start(launch: Launch) -> Result<Self> {
        ensure!(launch.program.is_file(), "Dart entrypoint does not exist");
        let mut adapter = Adapter::spawn(&launch.flutter, &launch.project)?;
        adapter.request(
            "initialize",
            json!({
                "clientID": "flutter-workbench", "clientName":"Flutter Flightdeck",
                "adapterID":"flutter", "linesStartAt1":true, "columnsStartAt1":true,
                "pathFormat":"path", "supportsRunInTerminalRequest":false,
                "supportsProgressReporting":true
            }),
        )?;
        Ok(Self {
            adapter,
            launch,
            configured: false,
            supports_terminate: false,
            status: Status::Connecting,
            output: VecDeque::new(),
            threads: BTreeMap::new(),
            active_thread: None,
            frames: Vec::new(),
            frame: None,
            scopes: Vec::new(),
            values: HashMap::new(),
            notice: String::new(),
            focus_frame: None,
            verified: BTreeMap::new(),
            inspections: HashMap::new(),
            breakpoint_requests: HashMap::new(),
            latest_breakpoint_request: HashMap::new(),
            generation: 0,
            stopping: None,
            app_started: false,
            startup_breakpoints: BTreeSet::new(),
        })
    }

    pub fn poll(&mut self, breakpoints: &Breakpoints) {
        for _ in 0..150 {
            let Ok(incoming) = self.adapter.incoming.try_recv() else {
                break;
            };
            let result = match incoming {
                Incoming::Message(message) => self.receive(&message, breakpoints),
                Incoming::Stderr(line) => {
                    self.log(line);
                    Ok(())
                }
                Incoming::Closed(error) => {
                    self.status = Status::Ended;
                    if let Some(error) = error {
                        self.log(error);
                    }
                    Ok(())
                }
            };
            if let Err(err) = result {
                self.notice = err.to_string();
                self.log(err.to_string());
            }
        }
        if self
            .stopping
            .is_some_and(|time| time.elapsed() > Duration::from_secs(5))
            && self.status == Status::Stopping
        {
            self.adapter.force_stop();
            self.status = Status::Ended;
            self.notice = "Flutter adapter did not disconnect in time".into();
        }
    }

    fn receive(&mut self, message: &Value, breakpoints: &Breakpoints) -> Result<()> {
        match message["type"].as_str() {
            Some("event") => self.event(message, breakpoints),
            Some("response") => self.response(message),
            Some("request") => self.adapter.reject_reverse_request(message),
            _ => Ok(()),
        }
    }

    fn event(&mut self, message: &Value, breakpoints: &Breakpoints) -> Result<()> {
        let body = &message["body"];
        match message["event"].as_str().unwrap_or_default() {
            "initialized" if self.status != Status::Stopping => {
                self.configured = true;
                for (path, lines) in breakpoints {
                    if let Some(seq) = self.set_breakpoints(path, lines)? {
                        self.startup_breakpoints.insert(seq);
                    }
                }
                self.finish_configuration()?;
            }
            "flutter.appStarted" => {
                self.app_started = true;
                if self.status == Status::Launching {
                    self.status = Status::Running;
                }
                self.notice.clear();
                self.adapter.request("threads", json!({}))?;
            }
            "output" => {
                if let Some(output) = body["output"].as_str() {
                    self.log(output.trim_end().to_string());
                }
            }
            "progressStart" | "progressUpdate" => {
                if let Some(summary) = body["message"].as_str().or(body["title"].as_str()) {
                    self.notice = summary.into();
                }
            }
            "progressEnd" => self.notice.clear(),
            "stopped" if self.status != Status::Stopping => {
                self.status = Status::Paused;
                self.active_thread = body["threadId"].as_i64();
                self.notice = body["description"]
                    .as_str()
                    .or(body["reason"].as_str())
                    .unwrap_or_default()
                    .into();
                self.inspect_stack()?;
            }
            "continued"
                if self.status == Status::Paused
                    && (body["allThreadsContinued"].as_bool() != Some(false)
                        || body["threadId"].as_i64() == self.active_thread) =>
            {
                self.status = Status::Running;
                self.reset_inspection();
            }
            "thread" => {
                if let Some(id) = body["threadId"].as_i64() {
                    match body["reason"].as_str() {
                        Some("started") => {
                            self.threads
                                .entry(id)
                                .or_insert_with(|| format!("Isolate {id}"));
                            self.adapter.request("threads", json!({}))?;
                        }
                        Some("exited") => {
                            self.threads.remove(&id);
                        }
                        _ => {}
                    }
                }
            }
            "breakpoint" => {
                let bp = &body["breakpoint"];
                if let (Some(path), Some(line), Some(verified)) = (
                    bp["source"]["path"].as_str(),
                    bp["line"].as_u64(),
                    bp["verified"].as_bool(),
                ) {
                    let path = PathBuf::from(path);
                    if breakpoints
                        .get(&path)
                        .is_some_and(|lines| lines.contains(&(line as usize)))
                    {
                        self.verified
                            .entry(path)
                            .or_default()
                            .insert(line as usize, verified);
                    }
                }
            }
            "terminated" | "exited" => {
                if self.status == Status::Stopping && self.supports_terminate {
                    let _ = self.adapter.disconnect();
                }
                self.status = Status::Ended;
                if body["exitCode"].as_i64().is_some_and(|code| code != 0) {
                    self.notice = format!("App exited with code {}", body["exitCode"]);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn response(&mut self, message: &Value) -> Result<()> {
        let body = &message["body"];
        let command = message["command"].as_str().unwrap_or_default();
        let seq = message["request_seq"].as_u64().unwrap_or_default();
        let breakpoint_request = self.breakpoint_requests.remove(&seq);
        let inspection = self.inspections.remove(&seq);
        let success = message["success"].as_bool() == Some(true);
        if let Some((path, lines)) = breakpoint_request {
            if success && self.latest_breakpoint_request.get(&path) == Some(&seq) {
                let flags = lines
                    .into_iter()
                    .zip(array(body, "breakpoints"))
                    .map(|(line, bp)| (line, bp["verified"].as_bool().unwrap_or_default()))
                    .collect();
                self.verified.insert(path, flags);
            }
            if self.startup_breakpoints.remove(&seq) {
                self.finish_configuration()?;
            }
        }
        if !success {
            if command == "terminate" && self.status == Status::Stopping {
                self.adapter.disconnect()?;
            }
            if matches!(
                command,
                "initialize" | "launch" | "configurationDone" | "disconnect"
            ) {
                self.status = Status::Ended;
            }
            let detail = message["message"]
                .as_str()
                .or(body["error"]["format"].as_str())
                .unwrap_or("Request failed");
            anyhow::bail!("{command}: {detail}");
        }
        match command {
            "initialize" if self.status == Status::Connecting => {
                self.supports_terminate = body["supportsTerminateRequest"].as_bool() == Some(true);
                self.status = Status::Launching;
                let mut args = vec!["-d".to_owned(), self.launch.device.clone()];
                if self.launch.capture_socket {
                    args.push("--dart-define=FLUTTER_WORKBENCH_CAPTURE=true".into());
                }
                if let Some(app) = &self.launch.application_binary {
                    args.push("--no-pub".into());
                    args.push(format!("--use-application-binary={}", app.display()));
                }
                self.adapter.request("launch", json!({
                    "cwd":self.launch.project, "program":self.launch.program, "toolArgs":args,
                    "noDebug":false, "debugSdkLibraries":false, "debugExternalPackageLibraries":false
                }))?;
            }
            "threads" => {
                let threads = array(body, "threads");
                if !threads.is_empty() {
                    self.threads = threads
                        .iter()
                        .filter_map(|thread| {
                            Some((thread["id"].as_i64()?, thread["name"].as_str()?.to_owned()))
                        })
                        .collect();
                }
            }
            _ => {}
        }
        if let Some((generation, inspection)) = inspection
            && generation == self.generation
            && self.status == Status::Paused
        {
            match inspection {
                Inspection::Stack => {
                    self.frames = array(body, "stackFrames");
                    if let Some(frame) = self.frames.first().and_then(|frame| frame["id"].as_i64())
                    {
                        self.select_frame(frame)?;
                    }
                }
                Inspection::Scopes => self.scopes = array(body, "scopes"),
                Inspection::Variables(reference) => {
                    self.values.insert(reference, array(body, "variables"));
                }
            }
        }
        Ok(())
    }

    fn finish_configuration(&mut self) -> Result<()> {
        if self.startup_breakpoints.is_empty() && self.status != Status::Stopping {
            self.adapter.request("configurationDone", json!({}))?;
        }
        Ok(())
    }

    pub fn set_breakpoints(&mut self, path: &Path, lines: &BTreeSet<usize>) -> Result<Option<u64>> {
        if !self.configured || matches!(self.status, Status::Stopping | Status::Ended) {
            return Ok(None);
        }
        let breakpoints: Vec<_> = lines.iter().map(|line| json!({"line":line})).collect();
        let seq = self.adapter.request(
            "setBreakpoints",
            json!({
                "source":{"path":path},"breakpoints":breakpoints
            }),
        )?;
        self.latest_breakpoint_request.insert(path.to_owned(), seq);
        self.breakpoint_requests
            .insert(seq, (path.to_owned(), lines.clone()));
        Ok(Some(seq))
    }

    fn inspect_stack(&mut self) -> Result<()> {
        self.reset_inspection();
        if let Some(thread) = self.active_thread {
            self.inspect(
                "stackTrace",
                json!({"threadId":thread, "levels":100}),
                Inspection::Stack,
            )?;
        }
        Ok(())
    }

    fn reset_inspection(&mut self) {
        self.generation += 1;
        self.frame = None;
        self.frames.clear();
        self.scopes.clear();
        self.values.clear();
        self.focus_frame = None;
    }

    pub fn select_frame(&mut self, id: i64) -> Result<()> {
        self.generation += 1;
        self.frame = Some(id);
        self.scopes.clear();
        self.values.clear();
        self.focus_frame = self.frames.iter().find(|frame| frame["id"] == id).cloned();
        self.inspect("scopes", json!({"frameId":id}), Inspection::Scopes)
    }

    pub fn load_variables(&mut self, reference: i64) -> Result<()> {
        if !self.values.contains_key(&reference)
            && !self.inspections.values().any(|(generation, inspection)| {
                *generation == self.generation
                    && matches!(inspection, Inspection::Variables(id) if *id == reference)
            })
        {
            self.inspect(
                "variables",
                json!({"variablesReference":reference}),
                Inspection::Variables(reference),
            )?;
        }
        Ok(())
    }

    fn inspect(&mut self, command: &str, args: Value, inspection: Inspection) -> Result<()> {
        let seq = self.adapter.request(command, args)?;
        self.inspections.insert(seq, (self.generation, inspection));
        Ok(())
    }

    pub fn motion(&mut self, command: &str) -> Result<()> {
        let thread = self
            .active_thread
            .or_else(|| {
                self.threads
                    .iter()
                    .find(|(_, name)| *name == "main")
                    .map(|(id, _)| *id)
            })
            .or_else(|| self.threads.keys().next().copied())
            .context("Waiting for a Dart isolate")?;
        self.adapter.request(command, json!({"threadId":thread}))?;
        Ok(())
    }

    pub fn has_started(&self) -> bool {
        self.app_started
    }

    pub fn reload(&mut self, restart: bool) -> Result<()> {
        ensure!(self.app_started, "Waiting for Flutter to finish starting");
        let request = if restart { "hotRestart" } else { "hotReload" };
        self.adapter.request(request, json!({"reason":"manual"}))?;
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        self.status = Status::Stopping;
        self.stopping = Some(Instant::now());
        if self.supports_terminate && self.app_started {
            self.adapter.request("terminate", json!({})).map(|_| ())
        } else {
            self.adapter.disconnect()
        }
    }

    fn log(&mut self, line: String) {
        if !line.is_empty() {
            self.output.push_back(line);
            if self.output.len() > 2000 {
                self.output.pop_front();
            }
        }
    }
}

fn array(value: &Value, key: &str) -> Vec<Value> {
    value[key].as_array().cloned().unwrap_or_default()
}
