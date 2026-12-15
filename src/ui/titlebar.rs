//! 系统标题栏（Windows 非客户区）跟随应用主题。
//!
//! eframe 0.29 虽然在 `egui::ViewportCommand` 里定义了 `SetTheme`，但它内部并没有处理这条命令，
//! 发出去会被静默丢弃，所以「暗色内容配白底标题栏」的问题一直存在。
//! Windows 上直接调 DWM 的沉浸式深色属性，切主题时即时生效。

/// 把窗口标题栏切成深色 / 浅色；不支持的平台上什么也不做。
#[cfg(target_os = "windows")]
pub fn apply(frame: &eframe::Frame, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as HWND;

    // 20 是 Win10 20H1 之后 / Win11 的属性号，19 是 Win10 1809~1909 的旧编号；
    // 目标系统不认识新编号时会返回失败，这里按顺序回退。
    let value: i32 = i32::from(dark);
    for attribute in [20u32, 19u32] {
        let result =
            unsafe { DwmSetWindowAttribute(hwnd, attribute, &value as *const i32 as *const _, 4) };
        if result >= 0 {
            return;
        }
    }
}

/// 非 Windows 平台的标题栏由窗口管理器负责，这里保持空实现。
#[cfg(not(target_os = "windows"))]
pub fn apply(_frame: &eframe::Frame, _dark: bool) {}
