use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

pub fn read_message(input: &mut impl BufRead) -> Result<Option<Value>> {
    let mut length = None;
    let mut header = String::new();
    let mut header_bytes = 0;
    loop {
        header.clear();
        let count = input.read_line(&mut header)?;
        if count == 0 {
            if header_bytes == 0 {
                return Ok(None);
            }
            bail!("Incomplete DAP header");
        }
        header_bytes += count;
        anyhow::ensure!(header_bytes <= 8192, "DAP header exceeds 8 KiB");
        let header = header.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = Some(value.trim().parse::<usize>()?);
        }
    }
    let length = length.context("DAP response is missing Content-Length")?;
    anyhow::ensure!(length <= 32 * 1024 * 1024, "DAP message exceeds 32 MiB");
    let mut payload = vec![0; length];
    input.read_exact(&mut payload)?;
    Ok(Some(serde_json::from_slice(&payload)?))
}

pub fn write_message(output: &mut impl Write, message: &Value) -> Result<()> {
    let payload = serde_json::to_vec(message)?;
    write!(output, "Content-Length: {}\r\n\r\n", payload.len())?;
    output.write_all(&payload)?;
    output.flush()?;
    Ok(())
}

pub enum Incoming {
    Message(Value),
    Stderr(String),
    Closed(Option<String>),
}

pub struct Adapter {
    child: Option<Child>,
    input: ChildStdin,
    pub incoming: Receiver<Incoming>,
    sequence: u64,
}

impl Adapter {
    pub fn spawn(flutter: &Path, project: &Path) -> Result<Self> {
        let mut child = Command::new(flutter)
            .arg("debug-adapter")
            .current_dir(project)
            .env("PATH", crate::simulator::tool_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .with_context(|| format!("Could not start {}", flutter.display()))?;
        let input = child.stdin.take().context("Missing DAP stdin")?;
        let mut stdout = BufReader::new(child.stdout.take().context("Missing DAP stdout")?);
        let stderr = BufReader::new(child.stderr.take().context("Missing DAP stderr")?);
        let (tx, incoming) = mpsc::sync_channel(512);
        let diagnostic = tx.clone();
        thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                if diagnostic.send(Incoming::Stderr(line)).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            loop {
                match read_message(&mut stdout) {
                    Ok(Some(message)) => {
                        if tx.send(Incoming::Message(message)).is_err() {
                            return;
                        }
                    }
                    result => {
                        let _ = tx.send(Incoming::Closed(result.err().map(|err| err.to_string())));
                        return;
                    }
                }
            }
        });
        Ok(Self {
            child: Some(child),
            input,
            incoming,
            sequence: 0,
        })
    }

    pub fn request(&mut self, command: &str, arguments: Value) -> Result<u64> {
        self.sequence += 1;
        write_message(
            &mut self.input,
            &json!({"seq":self.sequence,"type":"request","command":command,"arguments":arguments}),
        )?;
        Ok(self.sequence)
    }

    pub fn reject_reverse_request(&mut self, message: &Value) -> Result<()> {
        self.sequence += 1;
        write_message(
            &mut self.input,
            &json!({
                "seq": self.sequence, "type":"response", "success":false,
                "request_seq":message["seq"], "command":message["command"],
                "message":"Reverse request is unsupported by Flutter Flightdeck"
            }),
        )
    }

    pub fn force_stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            kill_group(&mut child);
        }
    }

    pub fn disconnect(&mut self) -> Result<()> {
        self.request("disconnect", json!({"terminateDebuggee":true}))
            .map(|_| ())
            .map_err(|err| anyhow!("Could not disconnect: {err}"))
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = self.disconnect();
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
            kill_group(&mut child);
        });
    }
}

fn kill_group(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let killed = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", child.id())])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !killed {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}
