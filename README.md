# flutter-flightdeck

App macOS viết bằng Rust để chạy Flutter trên iOS Simulator và xem lưu lượng API/socket. App đi kèm cấu hình cho `hongkong-mobile`, `lib/main.dart` và bundle ID `com.grooo.base.dev`.

## Sử dụng

Workbench dùng chế độ sáng cố định. Workbench mở ở Console. Chuyển giữa API, Socket, Console và Settings từ sidebar.

1. Mở `dist/Flutter Workbench.app`. Nếu cần đổi dự án, Flutter SDK, entrypoint hoặc bundle ID, mở **Settings**.
2. Chọn iOS simulator và bấm **Run**. Lần build đầu có thể mất vài phút. **Console** hiển thị tiến trình build và log Flutter. Sau một lần **Run** thành công, dùng **Run Last Build** để mở lại bản debug đã build mà bỏ qua bước build Xcode.
3. Mở **API** để xem URL đầy đủ và timeline. Với URL dài, chọn request và mở **Headers** để xem trọn URL hoặc bấm **Copy URL**. Bấm **Copy cURL** trong chi tiết request để sao chép lệnh tạo từ method, URL, headers và payload đã ghi. Lọc theo URL hoặc dùng `method:GET`, `status:4xx`, `domain:example.com`. Bấm tên cột để sắp xếp. Chọn một request để mở chi tiết bên phải, rồi kéo thanh chia để chỉnh độ rộng hai cột. **Compare** mở Request và Response cạnh nhau. Kéo thanh chia ở giữa để chỉnh độ rộng, hoặc kéo mép dưới từng khung để chỉnh độ cao riêng. Cột **Size** dùng giá trị `Content-Length` khi phản hồi cung cấp header này. Mở **Socket**, chọn kết nối bên trái, rồi dùng **All**, **Sent**, **Received** hoặc bộ lọc regex trong **Messages**. Chọn một dòng để xem và sao chép payload. **Logged bytes** là số byte UTF-8 của payload ghi trong log.
4. Bấm **Stop** khi kết thúc. **Hot Reload** và **Hot Restart** có trên thanh điều khiển trong phiên chạy.

Workbench đọc dữ liệu gốc của API và socket đi qua các logger Flutter. **Run** bật capture bằng `FLUTTER_WORKBENCH_CAPTURE` trong bản debug. Capture đầy đủ nằm trong `Library/Caches/logs/flutter-workbench.LOG` của simulator và bộ nhớ Workbench. File log ứng dụng dùng để lưu hoặc xuất cho mục đích khác vẫn dùng bộ che trường của dự án. Log cũ đã che không chứa giá trị để khôi phục.

Dùng **Hot Reload** khi đang sửa giao diện hoặc logic Dart trong một phiên. Dùng **Hot Restart** khi cần khởi tạo lại trạng thái Dart. Dùng **Run** để tạo bản mới sau khi sửa code native, cấu hình build hoặc dependency. **Run Last Build** luôn mở bản build đã lưu.

## Build và kiểm tra

Cần Xcode có runtime iOS Simulator, Flutter SDK cho dự án và Rust. Dùng `./macos/bundle.sh` để build và ký cục bộ app cho máy Mac đang build. Cấu hình Workbench lưu trong `~/Library/Application Support/Flutter Workbench/settings.json`.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked --example simulator_smoke -- \
  /Users/anhtv/Code/Grooo/hongkong-mobile com.grooo.base.dev
```

Smoke test dùng simulator đã boot và chạy entrypoint thật, đặt breakpoint, đọc call stack và biến, step, continue rồi chờ API và frame socket. Quá trình này sẽ khởi chạy và dừng phiên app trên simulator.
