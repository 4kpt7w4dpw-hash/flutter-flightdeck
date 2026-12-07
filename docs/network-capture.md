# Network capture

Flightdeck tails `Library/Caches/logs/flutter-workbench.LOG` inside the selected app's iOS Simulator data container. Set the correct iOS bundle ID in **Settings** so Flightdeck can locate the file.

In your HTTP interceptor and socket logger, append one line per event when `bool.fromEnvironment('FLUTTER_WORKBENCH_CAPTURE')` is true and the app is running in debug mode. Flightdeck sets this define when it builds your app. After adding or changing the logger, use **Run** to build it into the app.

Use the app's caches directory as the base path. For example, `getTemporaryDirectory()` from `path_provider` returns the caches directory on iOS. Create its `logs` subdirectory and append UTF-8 lines in the form `<timestamp>: [<label>] <JSON object>`.

## HTTP records

Give each request a unique `requestId` and use it again on the response or error. Include headers and payloads when your logger provides them. Use `HTTP Error` for a failed request.

```text
2026-12-07 10:00:00.010: [HTTP Request] {"requestId":"r1","method":"POST","url":"https://example.com/v1/orders","headers":{"Content-Type":"application/json"},"body":{"sku":"CAM-01","quantity":2}}
2026-12-07 10:00:00.095: [HTTP Response] {"requestId":"r1","method":"POST","url":"https://example.com/v1/orders","statusCode":201,"durationMs":85,"response":{"id":"ORD-1042","state":"confirmed"}}
```

## Socket records

Use a label ending in ` up` for sent frames and ` down` for received frames. Use the same transport label prefix and URL for frames on the same connection.

```text
2026-12-07 10:00:01.010: [websocket up] {"channel":"inventory","url":"wss://example.com/v1/live","payload":{"event":"subscribe"}}
2026-12-07 10:00:01.090: [websocket down] {"channel":"inventory","url":"wss://example.com/v1/live","payload":{"event":"inventory.updated","available":12}}
```

Omit or redact credentials and personal data in the logger before writing capture records. **Copy cURL** uses the request data from that log.
