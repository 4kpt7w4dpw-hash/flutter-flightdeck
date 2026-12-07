use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Deserialize)]
pub struct Device {
    pub name: String,
    pub udid: String,
    pub state: String,
    #[serde(rename = "isAvailable")]
    available: bool,
}

fn simctl(args: &[&str]) -> Result<String> {
    let output = Command::new("/usr/bin/xcrun")
        .arg("simctl")
        .args(args)
        .output()?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8(output.stdout)?.trim().into())
}

pub fn devices() -> Result<Vec<Device>> {
    let json: Value = serde_json::from_str(&simctl(&["list", "devices", "available", "-j"])?)?;
    let mut devices = Vec::new();
    let runtimes = json["devices"]
        .as_object()
        .context("CoreSimulator returned no device list")?;
    for (runtime, entries) in runtimes {
        if runtime.contains(".iOS-") {
            let entries: Vec<Device> = serde_json::from_value(entries.clone())?;
            devices.extend(entries.into_iter().filter(|device| device.available));
        }
    }
    devices.sort_by_key(|device| (device.state != "Booted", device.name.clone()));
    Ok(devices)
}

pub fn boot(device: &Device) -> Result<()> {
    if device.state != "Booted" {
        simctl(&["bootstatus", &device.udid, "-b"])?;
    }
    Command::new("/usr/bin/open")
        .args([
            "-a",
            "Simulator",
            "--args",
            "-CurrentDeviceUDID",
            &device.udid,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?
        .wait()?
        .success()
        .then_some(())
        .context("Could not open Simulator")
}

pub fn network_log(device: &str, bundle: &str) -> Result<PathBuf> {
    let path = simctl(&["get_app_container", device, bundle, "data"])?;
    Ok(PathBuf::from(path).join("Library/Caches/logs/flutter-workbench.LOG"))
}

pub fn tool_path() -> OsString {
    let mut paths = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        paths.extend([home.join(".pub-cache/bin"), home.join(".rbenv/shims")]);
    }
    paths.extend(
        [
            "/opt/homebrew/bin",
            "/opt/homebrew/sbin",
            "/usr/local/bin",
            "/usr/bin",
            "/bin",
            "/usr/sbin",
            "/sbin",
        ]
        .map(PathBuf::from),
    );
    env::join_paths(paths).expect("valid tool search paths")
}

pub fn flutter_for(project: &Path) -> Option<PathBuf> {
    let fvm = project.join(".fvm/flutter_sdk/bin/flutter");
    if fvm.is_file() {
        return Some(fvm);
    }
    let home = PathBuf::from(env::var_os("HOME")?);
    let configured = std::fs::read(project.join(".fvmrc"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|config| config["flutter"].as_str().map(str::to_owned));
    if let Some(version) = configured {
        let sdk = home.join("fvm/versions").join(version).join("bin/flutter");
        if sdk.is_file() {
            return Some(sdk);
        }
    }
    env::split_paths(&tool_path())
        .map(|path| path.join("flutter"))
        .chain([home.join("fvm/versions/3.41.2/bin/flutter")])
        .find(|path| path.is_file())
}
