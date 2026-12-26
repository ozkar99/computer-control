#![cfg(feature = "cli")]

use std::process::Command;

use serde_json::Value;

#[test]
fn cli_monitors_windows_cursor_and_screenshot_json() {
    let bin = env!("CARGO_BIN_EXE_computer-control");

    // 1. monitors --json
    let out = Command::new(bin)
        .args(["--json", "monitors"])
        .output()
        .expect("run monitors");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert!(!val["monitors"].as_array().unwrap().is_empty());
    assert!(val["virtual_display"]["width"].as_u64().unwrap() > 0);

    // 2. windows --json
    let out = Command::new(bin)
        .args(["--json", "windows"])
        .output()
        .expect("run windows");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert!(val["windows"].is_array());

    // 3. cursor --json
    let out = Command::new(bin)
        .args(["--json", "cursor"])
        .output()
        .expect("run cursor");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert!(val["x"].is_i64());
    assert!(val["y"].is_i64());

    // 4. screenshot --json -o <temp.jpg> --max-width 800
    let out_path = std::env::temp_dir().join("computer-control-cli-test.jpg");
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new(bin)
        .args([
            "--json",
            "screenshot",
            "--max-width",
            "800",
            "-o",
            out_path.to_str().unwrap(),
        ])
        .output()
        .expect("run screenshot");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: Value = serde_json::from_slice(&out.stdout).expect("valid json");
    assert_eq!(val["mime_type"], "image/jpeg");
    assert!(val["image_width"].as_u64().unwrap() <= 800);

    let bytes = std::fs::read(&out_path).expect("screenshot file written");
    assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
    let _ = std::fs::remove_file(&out_path);
}
