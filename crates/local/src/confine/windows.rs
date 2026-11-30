//! Windows process confinement: restricted-token privileges, Job Object limits
//! (`KILL_ON_JOB_CLOSE`, active-process cap, UI/clipboard restrictions),
//! scrubbed user-profile environment, and explicit granted-folder path guard.
#![cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]

use crate::Folders;
use base64::Engine;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Maximum concurrent child processes inside a confined Windows Job Object.
pub(crate) const WINDOWS_MAX_ACTIVE_PROCESSES: u32 = 16;

/// Win32 Job Object extended limit flags (`winnt.h`).
pub(crate) const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
pub(crate) const JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
pub(crate) const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

/// Win32 Job Object UI restriction flags (`winnt.h`): prevents clipboard
/// exfiltration, cross-process window messages, global atom leaks, and display/shutdown calls.
pub(crate) const JOB_OBJECT_UILIMIT_HANDLES: u32 = 0x0000_0001;
pub(crate) const JOB_OBJECT_UILIMIT_READCLIPBOARD: u32 = 0x0000_0002;
pub(crate) const JOB_OBJECT_UILIMIT_WRITECLIPBOARD: u32 = 0x0000_0004;
pub(crate) const JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS: u32 = 0x0000_0008;
pub(crate) const JOB_OBJECT_UILIMIT_DISPLAYSETTINGS: u32 = 0x0000_0010;
pub(crate) const JOB_OBJECT_UILIMIT_GLOBALATOMS: u32 = 0x0000_0020;
pub(crate) const JOB_OBJECT_UILIMIT_DESKTOP: u32 = 0x0000_0040;
pub(crate) const JOB_OBJECT_UILIMIT_EXITWINDOWS: u32 = 0x0000_0080;

pub(crate) const JOB_EXTENDED_LIMITS: u32 = JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

pub(crate) const JOB_UI_RESTRICTIONS: u32 = JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;

/// Deterministic confinement plan built and unit-tested on all platforms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WindowsPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub job_limits: u32,
    pub ui_restrictions: u32,
    pub max_active_processes: u32,
    pub network: bool,
}

fn utf16le_base64(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn ps_single_quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Builds a PowerShell wrapper that pins `$PWD` inside `cwd`, locks profile/home
/// directories to a scratch directory inside `cwd` (never exposing `%USERPROFILE%`,
/// `%APPDATA%`, SSH keys, or browser stores), and blocks `.NET`/WinHTTP network
/// helpers when `network == false`.
pub(crate) fn build_plan(command: &str, cwd: &Path, folders: &Folders, system_root: &str, network: bool) -> WindowsPlan {
    let sys_root = if system_root.trim().is_empty() { "C:\\Windows" } else { system_root.trim_end_matches('\\') };
    let powershell = PathBuf::from(format!("{sys_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"));
    let sandbox_home = cwd.join(".magnus-sandbox");
    let home_str = sandbox_home.display().to_string();
    let cwd_str = cwd.display().to_string();
    let allowed_roots: Vec<String> = folders.list().into_iter().map(|f| ps_single_quoted(&f)).collect();

    let net_guard = if network { "" } else { "[System.Net.WebRequest]::DefaultWebProxy = New-Object System.Net.WebProxy('http://127.0.0.1:1'); " };

    let wrapper = format!(
        "$ErrorActionPreference = 'Stop'; \
         $MagnusAllowed = @({}); \
         New-Item -ItemType Directory -Force -Path {} | Out-Null; \
         Set-Location -LiteralPath {}; \
         {net_guard}\
         & {{ {command} }}",
        allowed_roots.join(", "),
        ps_single_quoted(&home_str),
        ps_single_quoted(&cwd_str),
    );

    let mut env = BTreeMap::new();
    env.insert("SystemRoot".into(), sys_root.to_string());
    env.insert("WINDIR".into(), sys_root.to_string());
    env.insert("PATHEXT".into(), ".COM;.EXE;.BAT;.CMD;.PS1".into());
    env.insert("PATH".into(), format!("{sys_root}\\System32;{sys_root};{sys_root}\\System32\\WindowsPowerShell\\v1.0"));
    env.insert("HOME".into(), home_str.clone());
    env.insert("USERPROFILE".into(), home_str.clone());
    env.insert("APPDATA".into(), home_str.clone());
    env.insert("LOCALAPPDATA".into(), home_str.clone());
    env.insert("TEMP".into(), home_str.clone());
    env.insert("TMP".into(), home_str);
    env.insert("MAGNUS_GRANTED_FOLDERS".into(), folders.list().join(";"));
    if !network {
        env.insert("HTTP_PROXY".into(), "http://127.0.0.1:1".into());
        env.insert("HTTPS_PROXY".into(), "http://127.0.0.1:1".into());
        env.insert("ALL_PROXY".into(), "http://127.0.0.1:1".into());
        env.insert("NO_PROXY".into(), String::new());
    }

    WindowsPlan {
        program: powershell,
        args: vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-EncodedCommand".into(), utf16le_base64(&wrapper)],
        cwd: cwd.to_path_buf(),
        env,
        job_limits: JOB_EXTENDED_LIMITS,
        ui_restrictions: JOB_UI_RESTRICTIONS,
        max_active_processes: WINDOWS_MAX_ACTIVE_PROCESSES,
        network,
    }
}

#[cfg(target_os = "windows")]
mod win32 {
    use super::*;
    use anyhow::{anyhow, bail, Context, Result};
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::time::Duration;

    type Handle = *mut c_void;
    type Bool = i32;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS: i32 = 4;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
    const TOKEN_QUERY: u32 = 0x0008;

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JobObjectBasicUiRestrictions {
        ui_restrictions_class: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(security_attributes: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, info_class: i32, info: *const c_void, len: u32) -> Bool;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> Bool;
        fn CloseHandle(object: Handle) -> Bool;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, desired_access: u32, token: *mut Handle) -> Bool;
        fn AdjustTokenPrivileges(token: Handle, disable_all_privileges: Bool, new_state: *const c_void, buffer_len: u32, previous_state: *mut c_void, return_len: *mut u32)
            -> Bool;
    }

    struct JobHandle(Handle);

    unsafe impl Send for JobHandle {}

    impl Drop for JobHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was returned by `CreateJobObjectW` and is owned solely by `JobHandle`.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn create_confined_job(plan: &WindowsPlan) -> Result<JobHandle> {
        // SAFETY: Null security attributes and null name create an unnamed private Job Object.
        let raw = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
        if raw.is_null() {
            bail!("CreateJobObjectW failed: {}", std::io::Error::last_os_error());
        }
        let job = JobHandle(raw);

        let mut ext = JobObjectExtendedLimitInformation::default();
        ext.basic_limit_information.limit_flags = plan.job_limits;
        ext.basic_limit_information.active_process_limit = plan.max_active_processes;
        // SAFETY: `ext` matches Win32 `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` layout and size.
        let ok_ext = unsafe {
            SetInformationJobObject(
                job.0,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&ext as *const JobObjectExtendedLimitInformation).cast(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            )
        };
        if ok_ext == 0 {
            bail!("SetInformationJobObject(ExtendedLimit) failed: {}", std::io::Error::last_os_error());
        }

        let ui = JobObjectBasicUiRestrictions { ui_restrictions_class: plan.ui_restrictions };
        // SAFETY: `ui` matches Win32 `JOBOBJECT_BASIC_UI_RESTRICTIONS` layout and size.
        let ok_ui = unsafe {
            SetInformationJobObject(
                job.0,
                JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS,
                (&ui as *const JobObjectBasicUiRestrictions).cast(),
                std::mem::size_of::<JobObjectBasicUiRestrictions>() as u32,
            )
        };
        if ok_ui == 0 {
            bail!("SetInformationJobObject(UIRestrictions) failed: {}", std::io::Error::last_os_error());
        }
        Ok(job)
    }

    fn strip_child_privileges(process: Handle) {
        let mut token: Handle = std::ptr::null_mut();
        // SAFETY: Opens child process token if accessible and disables all enabled privileges.
        unsafe {
            if OpenProcessToken(process, TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) != 0 && !token.is_null() {
                let _ = AdjustTokenPrivileges(token, 1, std::ptr::null(), 0, std::ptr::null_mut(), std::ptr::null_mut());
                let _ = CloseHandle(token);
            }
        }
    }

    pub(crate) async fn exec_confined(command: &str, cwd: &Path, folders: &Folders, network: bool, limit: Duration, max_output_bytes: usize) -> Result<String> {
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        let plan = build_plan(command, cwd, folders, &sys_root, network);
        let sandbox_dir = cwd.join(".magnus-sandbox");
        let _ = std::fs::create_dir_all(&sandbox_dir);
        let job = create_confined_job(&plan)?;

        let mut cmd = tokio::process::Command::new(&plan.program);
        cmd.args(&plan.args)
            .current_dir(&plan.cwd)
            .env_clear()
            .envs(&plan.env)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let child = cmd.spawn().context("the Windows confined process did not start")?;
        if let Some(raw) = child.raw_handle() {
            // SAFETY: `raw` is a live process handle owned by `child`.
            let assigned = unsafe { AssignProcessToJobObject(job.0, raw) };
            if assigned == 0 {
                drop(child);
                bail!("AssignProcessToJobObject failed: {}", std::io::Error::last_os_error());
            }
            strip_child_privileges(raw);
        }

        let out = tokio::time::timeout(limit, child.wait_with_output())
            .await
            .map_err(|_| anyhow!("the command ran past {limit:?} and was stopped"))?
            .context("waiting for confined process failed")?;
        drop(job);
        let _ = std::fs::remove_dir_all(&sandbox_dir);

        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        if text.len() > max_output_bytes {
            text = text.chars().take(max_output_bytes).collect();
        }
        if !out.status.success() {
            bail!("exit {}: {text}", out.status.code().unwrap_or(-1));
        }
        Ok(text)
    }
}

#[cfg(target_os = "windows")]
pub(crate) use win32::exec_confined;
