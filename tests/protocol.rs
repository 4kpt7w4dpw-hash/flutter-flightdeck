use flutter_workbench::{
    dap::{read_message, write_message},
    network::{Event, Kind, Tail},
};
use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    io::{Cursor, Write},
};

#[test]
fn dap_frames_use_byte_lengths_and_leave_the_next_message_intact() {
    let payload = json!({"seq": 1, "output": "Tiếng Việt"});
    let mut buffer = Vec::new();
    write_message(&mut buffer, &payload).unwrap();
    write_message(&mut buffer, &json!({"seq": 2})).unwrap();
    let mut reader = Cursor::new(buffer);
    assert_eq!(read_message(&mut reader).unwrap(), Some(payload));
    assert_eq!(read_message(&mut reader).unwrap().unwrap()["seq"], 2);
    assert_eq!(read_message(&mut reader).unwrap(), None);
}

#[test]
fn decodes_api_results_and_socket_frames() {
    let api = Event::parse(r#"2026-12-06T10:00:00: [HTTP Response] {"statusCode":200,"method":"GET","url":"https://example.com","durationMs":14,"request":{},"response":{"ok":true}}"#).unwrap();
    assert_eq!(api.kind, Kind::Api);
    assert_eq!(api.body["response"]["ok"], true);
    let socket = Event::parse(
        r#"2026-12-06T10:00:00: [MDS down] {"channel":"mds:quote","payload":{"price":3}}"#,
    )
    .unwrap();
    assert_eq!(socket.kind, Kind::Socket);
    assert_eq!(socket.body["channel"], "mds:quote");
}

#[test]
fn tail_skips_history_keeps_partial_records_and_handles_rotation() {
    const LINE: &str =
        r#"2026-12-06T10:00:00: [HTTP Request] {"method":"GET","url":"https://example.com"}"#;
    let path = std::env::temp_dir().join(format!("workbench-test-{}", std::process::id()));
    fs::write(&path, format!("{LINE}\n")).unwrap();
    let mut tail = Tail::new(path.clone());
    assert!(tail.poll().unwrap().is_empty());
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    write!(file, "{LINE}").unwrap();
    assert!(tail.poll().unwrap().is_empty());
    writeln!(file).unwrap();
    assert_eq!(tail.poll().unwrap().len(), 1);
    let replacement = path.with_extension("new");
    let fresh = LINE.replace("10:00:00", "10:01:00");
    fs::write(&replacement, format!("{LINE}\n{LINE}\n{fresh}\n")).unwrap();
    fs::rename(replacement, &path).unwrap();
    assert_eq!(tail.poll().unwrap().len(), 1);
    fs::remove_file(path).unwrap();
}

#[test]
fn tail_follows_a_reinstalled_app_without_replaying_its_moved_history() {
    const OLD: &str =
        r#"2026-12-06 10:00:00.101: [HTTP Request] {"method":"GET","url":"https://example.com"}"#;
    const NEW: &str =
        r#"2026-12-06 10:01:00.005: [ttl-info up] {"channel":"ttl-info","payload":{"reqId":1}}"#;
    let root = std::env::temp_dir();
    let from = root.join(format!("workbench-old-sandbox-{}", std::process::id()));
    let to = root.join(format!("workbench-new-sandbox-{}", std::process::id()));
    fs::write(&from, format!("{OLD}\n")).unwrap();
    let mut tail = Tail::new(from.clone());
    assert!(tail.poll().unwrap().is_empty());
    fs::rename(&from, &to).unwrap();
    let mut file = OpenOptions::new().append(true).open(&to).unwrap();
    writeln!(file, "{NEW}").unwrap();
    assert!(tail.poll().unwrap().is_empty());
    tail.retarget(to.clone());
    let entries = tail.poll().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].kind, Kind::Socket);
    fs::remove_file(to).unwrap();
}
