use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

const KERNEL: &str = "Frameworks/App.framework/flutter_assets/kernel_blob.bin";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct BuildConfig {
    pub project: PathBuf,
    pub program: PathBuf,
    pub flutter: PathBuf,
    pub bundle: String,
}

#[derive(Deserialize, Serialize)]
pub struct CachedBuild {
    config: BuildConfig,
    app: PathBuf,
    kernel: KernelStamp,
}

#[derive(PartialEq, Eq, Deserialize, Serialize)]
struct KernelStamp {
    length: u64,
    modified: SystemTime,
}

impl KernelStamp {
    fn read(app: &Path) -> Option<Self> {
        let metadata = fs::metadata(app.join(KERNEL)).ok()?;
        Some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok()?,
        })
    }
}

impl CachedBuild {
    pub fn discover(config: BuildConfig) -> Option<Self> {
        let products = config.project.join("build/ios/iphonesimulator");
        let (app, kernel) = fs::read_dir(products)
            .ok()?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension()? != "app" {
                    return None;
                }
                let kernel = KernelStamp::read(&path)?;
                let bundle = Command::new("/usr/bin/plutil")
                    .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
                    .arg(path.join("Info.plist"))
                    .output()
                    .ok()?;
                (bundle.status.success()
                    && String::from_utf8_lossy(&bundle.stdout).trim() == config.bundle)
                    .then_some((path, kernel))
            })
            .max_by_key(|(_, kernel)| kernel.modified)?;
        Some(Self {
            config,
            app,
            kernel,
        })
    }

    pub fn reusable(&self, current: &BuildConfig) -> Option<&Path> {
        (current == &self.config
            && current
                .project
                .join(".dart_tool/package_config.json")
                .is_file()
            && KernelStamp::read(&self.app).as_ref() == Some(&self.kernel))
        .then_some(self.app.as_path())
    }
}
