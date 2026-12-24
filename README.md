# 9Shot

Chụp màn hình Windows 10/11 (64-bit) và chỉnh sửa ngay trên vùng vừa chụp. Viết bằng Rust, gọi thẳng Win32, một file exe, không cần cài thêm gì.

## Dùng

| Thao tác | Phím |
|---|---|
| Chụp vùng | `PrintScreen` hoặc `Ctrl+Alt+X`, hoặc bấm biểu tượng ở khay |
| Chụp toàn màn hình | `Ctrl+PrintScreen` |
| Chọn cả cửa sổ | Rê chuột tới cửa sổ rồi bấm một cái |
| Công cụ | `V` chọn, `A` mũi tên, `R` khung, `E` elip, `L` đường thẳng, `P` bút, `H` dạ quang, `T` chữ, `N` đánh số, `M` che thông tin |
| Đổi độ dày, cỡ chữ | Lăn chuột |
| Hình vuông/tròn, góc 45° | Giữ `Shift` khi kéo |
| Sửa lại chữ | Bấm đúp vào chữ |
| Xoá đối tượng đang chọn | `Delete` |
| Nhích vùng chọn / đối tượng | Phím mũi tên (`Shift` = 10 điểm ảnh) |
| Hoàn tác / làm lại | `Ctrl+Z` / `Ctrl+Y` |
| Sao chép và đóng | `Enter`, `Ctrl+C`, hoặc bấm đúp trong vùng chọn |
| Lưu nhanh / lưu thành | `Ctrl+S` / `Ctrl+Shift+S` (PNG, JPG) |
| Huỷ | `Esc` |

Ảnh lưu nhanh nằm ở `Pictures\9Shot`. Đổi phím tắt và thư mục: chuột phải biểu tượng khay > **Cấu hình…**, sửa xong chọn **Nạp lại cấu hình**.

**Windows 11 bấm PrintScreen lại mở Snipping Tool?** Vào Settings > Accessibility > Keyboard, tắt "Use the Print screen key to open screen capture", rồi mở lại 9Shot.

## Build

Chạy `build.bat`. Máy thiếu Rust hoặc Visual Studio Build Tools (C++) thì file này hỏi rồi tự cài bằng winget. Đẩy lên GitHub thì Actions tự build và để file exe trong mục Artifacts.

## Mã nguồn

- `main.rs`: khay hệ thống, phím tắt, menu
- `capture.rs`: chụp nhiều màn hình, dò cửa sổ
- `overlay.rs`: lớp phủ, chuột, bàn phím, vẽ lại từng phần
- `annot.rs`: các đối tượng chú thích
- `ui.rs`: thanh công cụ; `text.rs`: chữ (Segoe UI); `gfx.rs`: xử lý điểm ảnh
- `output.rs`: clipboard, PNG, JPG; `config.rs`: cấu hình

## Giới hạn

- Màn hình đang bật HDR có thể cho màu nhạt hơn thực tế.
- Nội dung có bảo vệ bản quyền (Netflix…) sẽ ra màu đen, do Windows chặn.
