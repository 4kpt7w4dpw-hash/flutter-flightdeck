# Flutter Flightdeck

**Run Flutter on iOS Simulator, hot reload, and inspect HTTP and WebSocket traffic from one macOS app.**

![Flutter Flightdeck demo showing a Flutter run, an HTTP request, Copy cURL, and WebSocket frames](docs/demo.gif)

Flightdeck shows the Flutter console alongside inspectors for traffic recorded by your app's debug logger. The demo uses a sample Flutter app and a local server.

## Features

- **Simulator controls** — Run and stop a Flutter app, hot reload or restart, and reopen the last successful simulator build.
- **HTTP inspector** — Filter by method, status, domain, or URL. Inspect headers and timing, compare request and response bodies, and copy a request as cURL.
- **WebSocket inspector** — Group frames by connection, filter sent or received messages, search payloads with regex, and copy individual messages.
- **Console** — Search Flutter build output and runtime logs.

## Quick start

1. Install Rust, Xcode with an iOS Simulator runtime, and the Flutter SDK required by your project. Run `flutter doctor` to check your setup.
2. Clone the repository and build the macOS app.

   ```sh
   git clone https://github.com/4kpt7w4dpw-hash/flutter-flightdeck.git
   cd flutter-flightdeck
   ./macos/bundle.sh
   open "dist/Flutter Flightdeck.app"
   ```

3. Open **Settings** and choose the Flutter project folder containing `pubspec.yaml`. Confirm the Flutter executable, Dart entrypoint, and iOS bundle ID.
4. Select an iOS Simulator and click **Run**. Open **Console** for build and runtime output. Use **Run Last Build** to relaunch the cached debug build after a successful run.

## Network capture

To populate the **API** and **Socket** views, add [Flightdeck capture records](docs/network-capture.md) to your Flutter debug logger. Flightdeck enables capture through a Dart define and reads the log from your app's simulator sandbox. The console and simulator controls work independently of the network log.

## Development

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
