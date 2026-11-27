//! Windows 进程创建（挂起启动）与提权工具
//!
//! 3DMigoto 必须在游戏创建 D3D11 设备**之前**挂上钩子，所以这里用
//! `CREATE_SUSPENDED` 把进程建出来，注入完成后再由调用方 `resume()` 放行。
//!
//! 另外移植了 SSMT4 的父进程伪装启动（`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`）：
//! 挂起创建官方启动器作为「假父进程」，再以它为父挂起创建游戏，
//! 绕过蛮啾 SDK 对「游戏必须由官方启动器拉起」的父进程校验。
//!
//! 还提供提权状态判断（官方平台要求管理员权限时，界面据此给提示）。

#[cfg(windows)]
pub use imp::{is_elevated, spawn_suspended, spawn_suspended_with_parent, Child};

#[cfg(not(windows))]
pub use stub::{is_elevated, spawn_suspended, spawn_suspended_with_parent, Child};

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, InitializeProcThreadAttributeList,
        OpenProcessToken, ResumeThread, TerminateProcess, UpdateProcThreadAttribute, CREATE_NO_WINDOW,
        CREATE_SUSPENDED, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
        STARTUPINFOEXW, STARTUPINFOW,
    };

    /// 当前进程是否已提权（以管理员身份运行）
    pub fn is_elevated() -> bool {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
            let mut len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut elevation as *mut TOKEN_ELEVATION as *mut std::ffi::c_void,
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            );
            CloseHandle(token);
            ok != 0 && elevation.TokenIsElevated != 0
        }
    }

    /// 以挂起状态创建出来的进程（主线程还没运行）
    pub struct Child {
        pub pid: u32,
        process: HANDLE,
        thread: HANDLE,
    }

    impl Child {
        /// 恢复主线程（挂起计数减一）
        pub fn resume(&self) -> Result<(), String> {
            let previous = unsafe { ResumeThread(self.thread) };
            if previous == u32::MAX {
                return Err(format!(
                    "恢复进程主线程失败: {}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(())
        }

        /// 进程句柄（供父进程伪装作为 `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS` 的值）
        pub fn process_handle(&self) -> isize {
            self.process as isize
        }

        /// 终止进程（父进程伪装完成后杀掉「假启动器」）
        pub fn terminate(&self) -> Result<(), String> {
            if unsafe { TerminateProcess(self.process, 0) } == 0 {
                return Err(format!(
                    "终止进程失败（pid={}）: {}",
                    self.pid,
                    std::io::Error::last_os_error()
                ));
            }
            Ok(())
        }
    }

    // 句柄只是内核对象引用，且由 Child 独占持有，跨线程转移不会产生别名
    unsafe impl Send for Child {}

    impl Drop for Child {
        fn drop(&mut self) {
            unsafe {
                if !self.thread.is_null() {
                    CloseHandle(self.thread);
                }
                if !self.process.is_null() {
                    CloseHandle(self.process);
                }
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// 拼命令行：`"exe" arg1 arg2`（含空格的参数加引号）
    fn command_line(exe: &Path, args: &[&str]) -> String {
        let mut line = format!("\"{}\"", exe.display());
        for arg in args {
            line.push(' ');
            if arg.contains(' ') {
                line.push('"');
                line.push_str(arg);
                line.push('"');
            } else {
                line.push_str(arg);
            }
        }
        line
    }

    /// 挂起创建进程（`parent` 不为空时伪装父进程，对应 SSMT4 的 EfmiParentLaunch）
    fn create(
        exe: &Path,
        work_dir: Option<&Path>,
        args: &[&str],
        parent: Option<HANDLE>,
    ) -> Result<Child, String> {
        let exe_wide = wide(&exe.to_string_lossy());
        let mut cmd_wide = wide(&command_line(exe, args));
        let dir_wide = work_dir.map(|dir| wide(&dir.to_string_lossy()));

        let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let created = if let Some(parent) = parent {
            // 1) 属性表只需放一个父进程属性
            let mut attribute_size = 0usize;
            unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut attribute_size) };
            if attribute_size == 0 {
                return Err(format!(
                    "获取父进程属性表大小失败: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let mut attribute_buffer = vec![0u8; attribute_size];
            let attribute_list: LPPROC_THREAD_ATTRIBUTE_LIST =
                attribute_buffer.as_mut_ptr().cast();

            // 2) 写入父进程属性（值必须是父进程**句柄**本身）
            let ok = unsafe {
                InitializeProcThreadAttributeList(attribute_list, 1, 0, &mut attribute_size)
                    != 0
                    && {
                        let parent_handle = parent;
                        UpdateProcThreadAttribute(
                            attribute_list,
                            0,
                            PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                            (&parent_handle as *const HANDLE).cast(),
                            std::mem::size_of::<HANDLE>(),
                            std::ptr::null_mut(),
                            std::ptr::null(),
                        ) != 0
                    }
            };
            if !ok {
                let err = std::io::Error::last_os_error();
                unsafe { DeleteProcThreadAttributeList(attribute_list) };
                return Err(format!("设置父进程属性失败: {}", err));
            }

            // 3) STARTUPINFOEXW + EXTENDED_STARTUPINFO_PRESENT 挂起创建
            let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
            startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = attribute_list;
            let flags: PROCESS_CREATION_FLAGS = EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW;
            let created = unsafe {
                CreateProcessW(
                    exe_wide.as_ptr(),
                    cmd_wide.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    flags,
                    std::ptr::null(),
                    dir_wide
                        .as_ref()
                        .map(|dir| dir.as_ptr())
                        .unwrap_or(std::ptr::null()),
                    &startup.StartupInfo,
                    &mut info,
                )
            };
            unsafe { DeleteProcThreadAttributeList(attribute_list) };
            created
        } else {
            let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
            startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            let flags: PROCESS_CREATION_FLAGS = CREATE_SUSPENDED | CREATE_NO_WINDOW;
            unsafe {
                CreateProcessW(
                    exe_wide.as_ptr(),
                    cmd_wide.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    flags,
                    std::ptr::null(),
                    dir_wide
                        .as_ref()
                        .map(|dir| dir.as_ptr())
                        .unwrap_or(std::ptr::null()),
                    &startup,
                    &mut info,
                )
            }
        };

        if created == 0 {
            return Err(format!(
                "创建进程失败（{}）: {}",
                exe.display(),
                std::io::Error::last_os_error()
            ));
        }

        Ok(Child {
            pid: info.dwProcessId,
            process: info.hProcess,
            thread: info.hThread,
        })
    }

    /// 挂起启动（`args` 为附加命令行参数，例如客户端要求的启动器标记）
    pub fn spawn_suspended(exe: &Path, work_dir: Option<&Path>, args: &[&str]) -> Result<Child, String> {
        if !exe.is_file() {
            return Err(format!("启动文件不存在: {}", exe.display()));
        }
        create(exe, work_dir, args, None)
    }

    /// 挂起启动并伪装父进程（`parent` 为假父进程的句柄）
    ///
    /// 移植自 SSMT4 `EfmiParentLaunch.hpp::StartWithParent`：内核在
    /// `CreateProcessW` 时直接认这个句柄对应的进程为父进程，用于绕过
    /// 蛮啾 SDK「游戏必须由官方启动器拉起」的父进程校验。
    /// 调用方负责假父进程的生命周期（用完 [`Child::terminate`]）。
    pub fn spawn_suspended_with_parent(
        exe: &Path,
        work_dir: Option<&Path>,
        args: &[&str],
        parent: isize,
    ) -> Result<Child, String> {
        if !exe.is_file() {
            return Err(format!("启动文件不存在: {}", exe.display()));
        }
        create(exe, work_dir, args, Some(parent as HANDLE))
    }
}

#[cfg(not(windows))]
mod stub {
    use std::path::Path;

    pub struct Child {
        pub pid: u32,
    }

    impl Child {
        pub fn resume(&self) -> Result<(), String> {
            Err("挂起启动仅支持 Windows".to_string())
        }

        pub fn process_handle(&self) -> isize {
            0
        }

        pub fn terminate(&self) -> Result<(), String> {
            Err("进程操作仅支持 Windows".to_string())
        }
    }

    pub fn spawn_suspended(_exe: &Path, _work_dir: Option<&Path>, _args: &[&str]) -> Result<Child, String> {
        Err("挂起启动仅支持 Windows".to_string())
    }

    pub fn spawn_suspended_with_parent(
        _exe: &Path,
        _work_dir: Option<&Path>,
        _args: &[&str],
        _parent: isize,
    ) -> Result<Child, String> {
        Err("挂起启动仅支持 Windows".to_string())
    }

    pub fn is_elevated() -> bool {
        false
    }
}
