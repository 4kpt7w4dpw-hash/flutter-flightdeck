use anyhow::{Context, Result, bail};
use flutter_workbench::{
    network::{Kind, SimulatorCapture},
    session::{Breakpoints, Launch, Session, Status},
    simulator,
};
use std::{
    env,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn main() -> Result<()> {
    let path = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .context("Pass the Flutter project directory")?;
    let path = path.canonicalize()?;
    let bundle = env::args()
        .nth(2)
        .context("Pass the simulator bundle identifier")?;
    let device = simulator::devices()?
        .into_iter()
        .find(|device| device.state == "Booted")
        .context("Boot an iOS Simulator")?;
    let program = path.join("lib/main.dart");
    let dart = std::fs::read_to_string(&program)?;
    let line = dart
        .lines()
        .position(|line| line.contains("WidgetsFlutterBinding.ensureInitialized()"))
        .context("No main breakpoint found")?
        + 1;
    let mut breaks = Breakpoints::from([(program.clone(), [line].into_iter().collect())]);
    let flutter = simulator::flutter_for(&path).context("No Flutter SDK")?;
    let mut capture = SimulatorCapture::new(device.udid.clone(), bundle);
    let mut session = Session::start(Launch {
        project: path,
        flutter,
        program: program.clone(),
        device: device.udid.clone(),
        capture_socket: true,
        application_binary: None,
    })?;
    let start = Instant::now();
    let mut status = Status::Connecting;
    let mut stage = 0;
    let mut api = false;
    let mut sockets = std::collections::BTreeSet::new();
    let mut active_since = None;
    while start.elapsed() < Duration::from_secs(480) {
        session.poll(&breaks);
        if session.status != status {
            status = session.status;
            println!("{} ({}s)", status.label(), start.elapsed().as_secs());
        }
        if status == Status::Ended {
            if stage == 4 {
                return Ok(());
            }
            for line in session.output.iter().rev().take(35).rev() {
                eprintln!("{line}");
            }
            bail!(
                "Session ended before completing smoke test: {}",
                session.notice
            );
        }
        if status == Status::Paused && !session.scopes.is_empty() {
            if stage == 0 {
                let frame = &session.frames[0];
                anyhow::ensure!(
                    frame["source"]["path"]
                        .as_str()
                        .is_some_and(|path| path == program.to_string_lossy()),
                    "Paused in unexpected source"
                );
                anyhow::ensure!(frame["line"] == line, "Paused on unexpected line");
                let scope = session.scopes[0]["variablesReference"]
                    .as_i64()
                    .context("No variables reference")?;
                session.load_variables(scope)?;
                if session.values.contains_key(&scope) {
                    println!("Verified Dart breakpoint, stack, scopes and variables");
                    session.motion("next")?;
                    stage = 1;
                }
            } else if stage == 1 && session.frames[0]["line"] != line {
                println!("Verified Step Over");
                breaks.clear();
                session.set_breakpoints(&program, &Default::default())?;
                session.motion("continue")?;
                stage = 2;
            }
        }
        if stage == 2 && status == Status::Running {
            session.reload(false)?;
            println!("Requested Hot Reload");
            active_since = Some(Instant::now());
            stage = 3;
        }
        for event in capture.poll()? {
            if !api
                && event.kind == Kind::Api
                && event.label == "HTTP Response"
                && !event.body["request"].is_null()
                && event.body["statusCode"].is_number()
                && event.body["durationMs"].is_number()
            {
                println!("Verified API response, request snapshot, status and timing");
                api = true;
            }
            if event.kind == Kind::Socket && sockets.insert(event.label.clone()) {
                println!("Verified socket capture {}", event.label);
            }
        }
        let socket_pair = sockets.iter().any(|label| label.ends_with(" up"))
            && sockets.iter().any(|label| label.ends_with(" down"));
        if stage == 3
            && api
            && socket_pair
            && active_since.is_some_and(|time| time.elapsed() > Duration::from_secs(12))
        {
            anyhow::ensure!(
                session.output.iter().any(|line| line.contains("Reloaded"))
                    || session.notice.is_empty(),
                "Reload did not complete"
            );
            session.stop()?;
            stage = 4;
        }
        thread::sleep(Duration::from_millis(150));
    }
    for line in session.output.iter().rev().take(35).rev() {
        eprintln!("{line}");
    }
    bail!(
        "Simulator smoke timed out at stage {stage}, API {api}, socket labels {sockets:?}: {}",
        session.notice
    );
}
