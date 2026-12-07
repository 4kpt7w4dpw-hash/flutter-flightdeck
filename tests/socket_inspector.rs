use flutter_workbench::{
    network::Event,
    socket::{Direction, Message, MessageFilter},
};

fn message(id: u64, line: &str) -> Message {
    Message::parse(id, Event::parse(line).unwrap()).unwrap()
}

#[test]
fn groups_messages_by_transport_and_endpoint_independently_of_topic() {
    let first = message(
        1,
        r#"2026-12-06 10:00:00.000: [mds up] {"channel":"quotes","url":"wss://example.com/ws","payload":{"event":"subscribe"}}"#,
    );
    let second = message(
        2,
        r#"2026-12-06 10:00:00.002: [mds down] {"channel":"orders","url":"wss://example.com/ws","payload":{"event":"publish"}}"#,
    );
    let other = message(
        3,
        r#"2026-12-06 10:00:00.005: [mds down] {"channel":"orders","url":"wss://example.net/ws","payload":{"event":"publish"}}"#,
    );
    assert_eq!(first.connection, second.connection);
    assert_ne!(first.connection, other.connection);
    assert_eq!(first.direction, Direction::Sent);
    assert_eq!(second.direction, Direction::Received);
    assert_eq!(second.time_of_day(), "10:00:00.002");
}

#[test]
fn direction_and_regex_filter_on_captured_payload_and_topic() {
    let entry = message(
        1,
        r#"2026-12-06T10:00:01: [mqtt down] {"channel":"quotes/hk","payload":{"price":42,"symbol":"TOB"}}"#,
    );
    let filter = MessageFilter::compile(r#"(quotes/hk|"price":42)"#).unwrap();
    assert!(filter.matches(&entry, Some(Direction::Received)));
    assert!(!filter.matches(&entry, Some(Direction::Sent)));
    assert!(
        !MessageFilter::compile("missing")
            .unwrap()
            .matches(&entry, None)
    );
    assert!(MessageFilter::compile("[").is_err());
}

#[test]
fn length_is_logged_utf8_bytes_and_legacy_endpoint_is_optional() {
    let entry = message(
        1,
        r#"2026-12-06 10:00:00.000: [ttl-info up] {"channel":"ttl-info","payload":"你好"}"#,
    );
    assert_eq!(entry.logged_bytes(), Some(6));
    assert!(entry.connection.endpoint.is_none());
    assert_eq!(entry.pretty_payload().as_deref(), Some("你好"));
}
