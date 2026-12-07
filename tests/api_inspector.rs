use flutter_workbench::{
    api::{Filter, Requests},
    network::Event,
};

fn event(line: &str) -> Event {
    Event::parse(line).unwrap()
}

#[test]
fn simultaneous_requests_update_the_correct_stable_row() {
    let mut requests = Requests::default();
    requests.push(10, event(r#"2026-12-06 23:59:59.980: [HTTP Request] {"requestId":"a","method":"POST","url":"https://example.com/v1/orders?state=open%20now&limit=20"}"#));
    requests.push(11, event(r#"2026-12-06 23:59:59.980: [HTTP Request] {"requestId":"b","method":"POST","url":"https://example.com/v1/orders?state=open%20now&limit=20"}"#));
    requests.push(12, event(r#"2026-12-07 00:00:00.010: [HTTP Response] {"requestId":"b","method":"POST","url":"https://example.com/v1/orders?state=open%20now&limit=20","statusCode":201,"durationMs":30,"headers":{"Content-Length":["123"]},"response":{"id":42}}"#));

    assert_eq!(requests.rows().len(), 2);
    let a = &requests.rows()[0];
    let b = &requests.rows()[1];
    assert!(a.pending());
    assert_eq!(b.id, 11);
    assert_eq!(b.status(), Some(201));
    assert_eq!(
        b.url(),
        "https://example.com/v1/orders?state=open%20now&limit=20"
    );
    assert_eq!(b.domain(), "example.com");
    assert_eq!(b.response_bytes(), Some(123));
    assert_eq!(b.end_ms().unwrap() - b.start_ms().unwrap(), 30);
    assert_eq!(b.response_body().unwrap()["id"], 42);
}

#[test]
fn legacy_capture_matches_with_snapshot_and_timing_without_guessing() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-06 10:00:00.000: [HTTP Request] {"method":"GET","url":"https://example.com/v1","headers":{},"query":{},"body":null}"#));
    requests.push(2, event(r#"2026-12-06 10:00:00.012: [HTTP Request] {"method":"GET","url":"https://example.com/v1","headers":{},"query":{},"body":null}"#));
    requests.push(3, event(r#"2026-12-06 10:00:00.054: [HTTP Error] {"method":"GET","url":"https://example.com/v1","durationMs":42,"statusCode":503,"request":{"method":"GET","url":"https://example.com/v1","headers":{},"query":{},"body":null}}"#));
    requests.push(4, event(r#"2026-12-06 10:00:00.055: [HTTP Response] {"requestId":"unseen","method":"GET","url":"https://example.com/v1","statusCode":200,"durationMs":55}"#));

    assert_eq!(requests.rows().len(), 3);
    assert!(requests.rows()[0].pending());
    assert_eq!(requests.rows()[1].status(), Some(503));
    assert!(requests.rows()[1].failed());
    assert_eq!(requests.rows()[2].id, 4);
    let filter = Filter::parse("method:get domain:example.com status:5xx /v1");
    assert!(filter.matches(&requests.rows()[1]));
    assert!(!filter.matches(&requests.rows()[2]));
}

#[test]
fn clearing_requests_does_not_resurrect_an_in_flight_row() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-06 10:00:00.000: [HTTP Request] {"requestId":"old","method":"GET","url":"https://example.com/v1"}"#));
    requests.clear();
    requests.push(2, event(r#"2026-12-06 10:00:00.054: [HTTP Response] {"requestId":"old","method":"GET","url":"https://example.com/v1","statusCode":200,"durationMs":54}"#));
    assert!(requests.rows().is_empty());
}

#[test]
fn copy_curl_preserves_request_arguments_when_pasted_into_a_shell() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-07 10:00:00: [HTTP Request] {"method":"POST","url":"https://example.com/v1?a=1&search=it's","query":{"a":1},"headers":{"Authorization":"Bearer example","Content-Type":"application/json","Content-Length":999,"X-Empty":"","X-Tag":["one","two"]},"body":{"message":"it's $HOME `hello`"}}"#));

    let command = requests.rows()[0].curl_command().unwrap();
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("curl() {{ printf '%s\\n' \"$@\"; }}\n{command}"))
        .output()
        .unwrap();

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "--globoff\n--request\nPOST\n--url\nhttps://example.com/v1?a=1&search=it's\n",
            "--header\nAuthorization: Bearer example\n--header\nContent-Type: application/json\n",
            "--header\nX-Empty;\n--header\nX-Tag: one\n--header\nX-Tag: two\n",
            "--data-raw\n{\"message\":\"it's $HOME `hello`\"}\n"
        )
    );
}

#[test]
fn copy_curl_uses_the_legacy_request_body_and_never_uses_response_headers() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-07 10:00:00: [HTTP Response] {"method":"PUT","url":"https://example.com/v1","request":"@literal\ntext","headers":{"Set-Cookie":["response only"]},"response":{"message":"response only"}}"#));
    let command = requests.rows()[0].curl_command().unwrap();
    assert!(command.ends_with("--data-raw '@literal\ntext'"));
    assert!(!command.contains("response only"));
}

#[test]
fn copy_curl_reports_multipart_files_that_were_not_captured() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-07 10:00:00: [HTTP Request] {"method":"POST","url":"https://example.com/upload","body":{"type":"multipart/form-data","fields":{"description":"A file"},"files":[{"field":"upload","filename":"report.pdf","length":100}]}}"#));
    assert_eq!(
        requests.rows()[0].curl_command(),
        Err("The request log does not include the uploaded file contents.")
    );
}

#[test]
fn copy_curl_encodes_structured_form_body() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-07 10:00:00: [HTTP Request] {"method":"POST","url":"https://example.com/form","headers":{"content-type":"application/x-www-form-urlencoded; charset=utf-8"},"body":{"note":"a b&c","tag":["one","two"]}}"#));
    let command = requests.rows()[0].curl_command().unwrap();
    assert!(command.ends_with("--data-raw 'note=a+b%26c&tag=one&tag=two'"));
}

#[test]
fn copy_curl_decodes_binary_body_into_curl_stdin() {
    let mut requests = Requests::default();
    requests.push(1, event(r#"2026-12-07 10:00:00: [HTTP Request] {"method":"POST","url":"https://example.com/file","body":{"type":"binary","length":3,"base64":"AEAK"}}"#));
    let command = requests.rows()[0].curl_command().unwrap();
    assert!(command.ends_with("--data-binary '@-'"));
    let output = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("curl() {{ cat; }}\n{command}"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"\0@\n");
}
