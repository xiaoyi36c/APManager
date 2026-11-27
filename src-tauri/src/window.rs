//! Windows 窗口工具：按标题关键字找到窗口并恢复到前台
//!
//! 用于把 TapTap 平台客户端窗口唤到前台，
//! 让用户可以直接启动游戏。

/// 按标题关键字查找窗口并置前（找到返回 true）
#[cfg(windows)]
pub fn focus_by_title_keyword(keyword: &str) -> bool {
    use std::cell::RefCell;

    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
        ShowWindow, SW_RESTORE,
    };

    thread_local! {
        static KEYWORD: RefCell<String> = const { RefCell::new(String::new()) };
        static FOUND: RefCell<Option<isize>> = const { RefCell::new(None) };
    }

    KEYWORD.with(|k| *k.borrow_mut() = keyword.to_string());
    FOUND.with(|f| *f.borrow_mut() = None);

    unsafe extern "system" fn callback(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        let hit = KEYWORD.with(|k| title.contains(&k.borrow().clone()));
        if hit {
            FOUND.with(|f| *f.borrow_mut() = Some(hwnd as isize));
            return 0; // 停止枚举
        }
        1
    }

    unsafe {
        EnumWindows(Some(callback), 0);
    }

    let handle = FOUND.with(|f| *f.borrow());
    match handle {
        Some(hwnd) => unsafe {
            ShowWindow(hwnd as HWND, SW_RESTORE);
            SetForegroundWindow(hwnd as HWND);
            true
        },
        None => false,
    }
}

/// 非 Windows 平台无窗口操作
#[cfg(not(windows))]
pub fn focus_by_title_keyword(_keyword: &str) -> bool {
    false
}

/// 等待指定 pid 的游戏主窗口出现（SSMT4 WaitForGameWindow 移植）
///
/// 判定条件与 SSMT4 `FindGameWindow` 一致：可见、非工具窗口、标题非空、
/// 尺寸 ≥ 320x200（排除启动器小窗 / 消息框）。超时返回 false。
///
/// 用途：父进程伪装的假父进程要等游戏窗口出现（SDK 初始化仍可能校验父进程
/// 存活）后再终止，不能 resume 后立刻杀。
#[cfg(windows)]
pub fn wait_for_game_window(pid: u32, timeout_secs: u64) -> bool {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, EnumWindows,
        GetWindowTextLengthW, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    thread_local! {
        static TARGET_PID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        static FOUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    unsafe extern "system" fn callback(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        let mut window_pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut window_pid);
        if window_pid != TARGET_PID.with(|t| t.get()) || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        if GetWindowLongW(hwnd, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW as i32) != 0 {
            return 1;
        }
        if GetWindowTextLengthW(hwnd) == 0 {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        if rect.right - rect.left < 320 || rect.bottom - rect.top < 200 {
            return 1;
        }
        FOUND.with(|f| f.set(true));
        0 // 停止枚举
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    loop {
        TARGET_PID.with(|t| t.set(pid));
        FOUND.with(|f| f.set(false));
        unsafe { EnumWindows(Some(callback), 0) };
        if FOUND.with(|f| f.get()) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// 非 Windows 平台无窗口枚举
#[cfg(not(windows))]
pub fn wait_for_game_window(_pid: u32, _timeout_secs: u64) -> bool {
    false
}
