use flutter_workbench::prebuilt::{BuildConfig, CachedBuild};
use std::fs;

#[test]
fn cache_reuses_only_matching_unchanged_debug_bundles() {
    let root = std::env::temp_dir().join(format!("workbench-prebuilt-{}", std::process::id()));
    let app = root.join("build/ios/iphonesimulator/Runner.app");
    let kernel = app.join("Frameworks/App.framework/flutter_assets/kernel_blob.bin");
    fs::create_dir_all(kernel.parent().unwrap()).unwrap();
    fs::create_dir_all(root.join(".dart_tool")).unwrap();
    fs::write(root.join(".dart_tool/package_config.json"), "{}").unwrap();
    fs::write(&kernel, "debug fixture").unwrap();
    fs::write(app.join("Info.plist"), r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>local.fixture</string></dict></plist>"#).unwrap();

    let config = BuildConfig {
        project: root.clone(),
        program: root.join("lib/main.dart"),
        flutter: root.join("sdk/bin/flutter"),
        bundle: "local.fixture".into(),
    };
    let cached = CachedBuild::discover(config.clone()).unwrap();
    assert_eq!(cached.reusable(&config), Some(app.as_path()));
    let other = BuildConfig {
        program: root.join("lib/alternate.dart"),
        ..config.clone()
    };
    assert!(cached.reusable(&other).is_none());
    fs::write(&kernel, "an externally rebuilt fixture").unwrap();
    assert!(cached.reusable(&config).is_none());
    fs::remove_dir_all(root).unwrap();
}
