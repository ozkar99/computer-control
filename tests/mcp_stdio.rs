#![cfg(feature = "mcp")]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use base64::Engine as _;
use serde_json::{Value, json};

fn send_json(stdin: &mut impl Write, msg: &Value) {
    writeln!(stdin, "{msg}").expect("failed to write JSON-RPC message");
    stdin.flush().expect("failed to flush stdin");
}

fn read_response(reader: &mut impl BufRead, expected_id: u64) -> Value {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).expect("failed to read stdout");
        assert!(n > 0, "MCP server closed stdout unexpectedly");
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(trimmed)
            .unwrap_or_else(|e| panic!("invalid JSON from MCP server: {e}\nline: {trimmed}"));
        if val.get("id").and_then(Value::as_u64) == Some(expected_id) {
            return val;
        }
    }
}

#[test]
fn mcp_stdio_end_to_end_discovery_and_screenshot() {
    let bin = env!("CARGO_BIN_EXE_computer-control-mcp");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn computer-control-mcp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    // 1. Initialize handshake
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "integration-test", "version": "0.1.0" }
            }
        }),
    );
    let init = read_response(&mut reader, 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "computer-control");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    );

    // 2. List tools
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    );
    let tools_resp = read_response(&mut reader, 2);
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for expected in [
        "list_monitors",
        "list_windows",
        "screenshot",
        "focus_window",
        "get_cursor_position",
        "move_mouse",
        "click",
        "drag",
        "scroll",
        "type_text",
        "press_key",
        "hotkey",
        "wait",
        "batch",
    ] {
        assert!(
            names.contains(&expected),
            "missing expected tool '{expected}' in {names:?}"
        );
    }

    // 3. Call list_monitors
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "list_monitors",
                "arguments": {}
            }
        }),
    );
    let mon_resp = read_response(&mut reader, 3);
    assert_ne!(mon_resp["result"]["isError"], json!(true));
    let mon_text = mon_resp["result"]["content"][0]["text"].as_str().unwrap();
    let mon_json: Value = serde_json::from_str(mon_text).unwrap();
    assert!(!mon_json["monitors"].as_array().unwrap().is_empty());

    // 4. Call list_windows
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "list_windows",
                "arguments": { "include_minimized": false }
            }
        }),
    );
    let win_resp = read_response(&mut reader, 4);
    assert_ne!(win_resp["result"]["isError"], json!(true));

    // 5. Call bandwidth-aware JPEG screenshot (max_width=800)
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "screenshot",
                "arguments": {
                    "target": "primary",
                    "format": "jpeg",
                    "quality": 70,
                    "max_width": 800
                }
            }
        }),
    );
    let shot_resp = read_response(&mut reader, 5);
    assert_ne!(shot_resp["result"]["isError"], json!(true));
    let content = shot_resp["result"]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);

    let meta: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(meta["mime_type"], "image/jpeg");
    assert!(meta["image_width"].as_u64().unwrap() <= 800);
    let byte_size = meta["byte_size"].as_u64().unwrap();
    println!(
        "MCP screenshot: {}x{} JPEG = {} KB (source {}x{})",
        meta["image_width"],
        meta["image_height"],
        byte_size / 1024,
        meta["source_width"],
        meta["source_height"]
    );

    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/jpeg");
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(content[1]["data"].as_str().unwrap())
        .expect("valid base64");
    assert_eq!(&decoded[..2], &[0xFF, 0xD8]); // Valid JPEG SOI marker

    // 6. Call get_cursor_position
    send_json(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "get_cursor_position",
                "arguments": {}
            }
        }),
    );
    let cur_resp = read_response(&mut reader, 6);
    assert_ne!(cur_resp["result"]["isError"], json!(true));

    // Close stdin and verify clean shutdown
    drop(stdin);
    let status = child.wait().expect("failed to wait for child");
    assert!(status.success(), "server exited with status {status}");
}
