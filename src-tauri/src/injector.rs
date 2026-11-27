//! 原生注入器（内置后端，无外部注入器 dll）
//!
//! 复用 SSMT4 `DirectInjector` 验证过的注入语义：
//!
//! 1. `OpenProcess` 打开目标进程
//! 2. 轮询模块表等目标进程的 `kernel32.dll` 就绪（刚 resume 的进程还没初始化完，
//!    模块表取不到；超时后退回本进程基址 —— x64 + Win8 起系统 dll 基址一致）
//! 3. `VirtualAllocEx` + `WriteProcessMemory` 写入 dll 绝对路径
//! 4. `CreateRemoteThreadEx(LoadLibraryW)` 加载载荷
//! 5. 校验模块表里出现载荷文件名（LoadLibraryW 返回非 0 但模块没落地也算失败）
//!
//! Hook 模式（全局窗口钩子）已随 h3dloader 移除：配置里遗留的 `hook`
//! 解析为 Direct 行为。

#[cfg(windows)]
pub use imp::inject_native;
#[cfg(not(windows))]
pub use stub::inject_native;

/// 注入方式（与配置里的 `inject_mode` 对应；`hook` 仅作配置兼容，行为等同 Direct）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectMode {
    /// 远程线程注入
    Direct,
    /// 配置兼容别名，行为等同 [`InjectMode::Direct`]
    Hook,
}

impl InjectMode {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "hook" => Self::Hook,
            _ => Self::Direct,
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, HANDLE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W,
        TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress,
    };
    use windows_sys::Win32::System::Memory::{
        VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
    };
    use windows_sys::Win32::System::Threading::{
        CreateRemoteThreadEx, OpenProcess, WaitForSingleObject, GetExitCodeThread,
        PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ,
        PROCESS_VM_WRITE,
    };

    fn wide_path(path: &Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// 轮询目标进程模块表，取 `module` 的远程基址（就绪前返回 None）
    fn remote_module_base(pid: u32, module: &str) -> Option<usize> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut entry: MODULEENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
            let want = module.to_ascii_lowercase();
            let mut found = None;
            if Module32FirstW(snap, &mut entry) != 0 {
                loop {
                    let len = entry
                        .szModule
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szModule.len());
                    let name = String::from_utf16_lossy(&entry.szModule[..len]);
                    if name.eq_ignore_ascii_case(&want) {
                        found = Some(entry.modBaseAddr as usize);
                        break;
                    }
                    if Module32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            found
        }
    }

    /// 目标进程模块表里是否已出现 `module`
    fn module_present(pid: u32, module: &str) -> bool {
        remote_module_base(pid, module).is_some()
    }

    /// 原生 Direct 注入：等 kernel32 就绪 → 远程 `LoadLibraryW` → 校验模块落载
    ///
    /// `timeout_ms` 为整个注入流程（含等待）的上限。成功返回 Ok；
    /// 失败返回带原因的中文错误。
    pub fn inject_native(pid: u32, dll_path: &Path, timeout_ms: u64) -> Result<(), String> {
        if !dll_path.is_file() {
            return Err(format!("待注入的 dll 不存在: {}", dll_path.display()));
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);

        let access = PROCESS_CREATE_THREAD
            | PROCESS_QUERY_INFORMATION
            | PROCESS_VM_OPERATION
            | PROCESS_VM_WRITE
            | PROCESS_VM_READ;
        let process = unsafe { OpenProcess(access, 0, pid) };
        if process.is_null() {
            return Err(format!(
                "打开目标进程失败（pid={pid}）: {}",
                std::io::Error::last_os_error()
            ));
        }

        let result = inject_via_process(process, pid, dll_path, deadline);
        unsafe { CloseHandle(process) };
        result
    }

    /// 在已打开的进程句柄上完成注入流程（内部 FFI 调用各自包在 `unsafe` 块里）
    fn inject_via_process(
        process: HANDLE,
        pid: u32,
        dll_path: &Path,
        deadline: Instant,
    ) -> Result<(), String> {
        // 1) 等目标进程的 kernel32 就绪（SSMT4 语义：远程 LoadLibraryW 模块可用才注入）
        let mut remote_k32 = None;
        while Instant::now() < deadline {
            if let Some(base) = remote_module_base(pid, "kernel32.dll") {
                remote_k32 = Some(base);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let Some(remote_k32) = remote_k32 else {
            return Err("目标进程 kernel32.dll 迟迟未就绪（进程可能未正常启动）".to_string());
        };

        // 2) 本进程 LoadLibraryW 的 RVA → 远程地址（kernel32 就绪后必然可解析）
        let k32_wide: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        let local_k32 = unsafe { GetModuleHandleW(k32_wide.as_ptr()) } as usize;
        let load_library_name: Vec<u8> = b"LoadLibraryW\0".to_vec();
        let local_load_library = unsafe { GetProcAddress(local_k32 as *mut c_void, load_library_name.as_ptr()) };
        let Some(local_load_library) = local_load_library else {
            return Err("本进程无法定位 LoadLibraryW".to_string());
        };
        let remote_load_library = (remote_k32 + (local_load_library as usize - local_k32)) as *const c_void;

        // 3) 写入 dll 绝对路径
        let path = wide_path(dll_path);
        let size = path.len() * std::mem::size_of::<u16>();
        let remote_mem = unsafe {
            VirtualAllocEx(
                process,
                std::ptr::null(),
                size,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if remote_mem.is_null() {
            return Err(format!(
                "目标进程内存分配失败: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut written = 0usize;
        let ok = unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory(
                process,
                remote_mem,
                path.as_ptr() as *const c_void,
                size,
                &mut written,
            )
        };
        if ok == 0 || written != size {
            unsafe { VirtualFreeEx(process, remote_mem, 0, MEM_RELEASE) };
            return Err("向目标进程写入 dll 路径失败".to_string());
        }

        // 4) 远程线程执行 LoadLibraryW；退出码非 0 = 加载成功
        type ThreadStart = unsafe extern "system" fn(*mut c_void) -> u32;
        let start: ThreadStart = unsafe { std::mem::transmute(remote_load_library) };
        let thread = unsafe {
            CreateRemoteThreadEx(
                process,
                std::ptr::null(),
                0,
                Some(start),
                remote_mem,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if thread.is_null() {
            unsafe { VirtualFreeEx(process, remote_mem, 0, MEM_RELEASE) };
            return Err(format!(
                "创建远程线程失败（可能被反作弊拦截）: {}",
                std::io::Error::last_os_error()
            ));
        }

        let wait = unsafe { WaitForSingleObject(thread, 10_000) };
        let mut loaded = false;
        if wait == 0 {
            let mut exit_code: u32 = 0;
            unsafe { GetExitCodeThread(thread, &mut exit_code) };
            loaded = exit_code != 0;
        }
        unsafe { CloseHandle(thread) };
        unsafe { VirtualFreeEx(process, remote_mem, 0, MEM_RELEASE) };

        if !loaded {
            return Err("目标进程加载 dll 失败（LoadLibraryW 返回 0，DllMain 初始化失败）".to_string());
        }

        // 5) 校验模块真正落地（SSMT4 语义：不冒充成功）
        let dll_name = dll_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let verify_deadline = Instant::now() + Duration::from_secs(5);
        while !module_present(pid, &dll_name) {
            if Instant::now() >= verify_deadline {
                return Err(format!(
                    "远程线程已执行但模块表里未出现 {}（可能被安全机制卸载）",
                    dll_name
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod stub {
    use std::path::Path;

    pub fn inject_native(_pid: u32, _dll_path: &Path, _timeout_ms: u64) -> Result<(), String> {
        Err("注入仅支持 Windows".to_string())
    }
}
