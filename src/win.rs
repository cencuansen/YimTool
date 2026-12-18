//! 最小化的 Win32 FFI 封装（不依赖 windows-sys，减小体积与依赖风险）
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::path::PathBuf;

pub type HANDLE = *mut c_void;
pub type HWND = *mut c_void;
pub type HKEY = *mut c_void;

type BOOL = i32;

const INVALID_HANDLE_VALUE: HANDLE = (-1isize) as HANDLE;
const TH32CS_SNAPPROCESS: u32 = 0x2;
const TH32CS_SNAPMODULE: u32 = 0x8;
const TH32CS_SNAPMODULE32: u32 = 0x10;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const HKEY_CURRENT_USER: HKEY = (-2147483647isize) as HKEY;
const HKEY_LOCAL_MACHINE: HKEY = (-2147483646isize) as HKEY;
const RRF_RT_REG_SZ_EXPAND: u32 = 0x2 | 0x4;
const ERROR_MORE_DATA: i32 = 234;
const SW_SHOWNORMAL: i32 = 1;

#[repr(C)]
struct PROCESSENTRY32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
struct MODULEENTRY32W {
    dw_size: u32,
    th32_module_id: u32,
    th32_process_id: u32,
    glblcnt_usage: u32,
    proccnt_usage: u32,
    mod_base_addr: *mut u8,
    mod_base_size: u32,
    h_module: HANDLE,
    sz_module: [u16; 256],
    sz_exe_path: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> HANDLE;
    fn Process32FirstW(h_snapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn Process32NextW(h_snapshot: HANDLE, lppe: *mut PROCESSENTRY32W) -> BOOL;
    fn Module32FirstW(h_snapshot: HANDLE, lpme: *mut MODULEENTRY32W) -> BOOL;
    fn Module32NextW(h_snapshot: HANDLE, lpme: *mut MODULEENTRY32W) -> BOOL;
    fn CloseHandle(h_object: HANDLE) -> BOOL;
    fn OpenProcess(dw_desired_access: u32, b_inherit_handle: BOOL, dw_process_id: u32) -> HANDLE;
    fn QueryFullProcessImageNameW(
        h_process: HANDLE,
        dw_flags: u32,
        lp_exe_name: *mut u16,
        lpdw_size: *mut u32,
    ) -> BOOL;
    fn GetCurrentProcessId() -> u32;
    fn GetModuleHandleW(lp_module_name: *const u16) -> HANDLE;
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MONITORINFO {
    cb_size: u32,
    rc_monitor: RECT,
    rc_work: RECT,
    dw_flags: u32,
}

const MONITOR_DEFAULTTONEAREST: u32 = 2;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(
        hwnd: HWND,
        dw_attribute: u32,
        pv_attribute: *mut c_void,
        cb_attribute: u32,
    ) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(lp_enum_func: extern "system" fn(HWND, isize) -> BOOL, l_param: isize) -> BOOL;
    fn GetWindowThreadProcessId(h_wnd: HWND, lpdw_process_id: *mut u32) -> u32;
    fn GetClassNameW(h_wnd: HWND, lp_class_name: *mut u16, n_max_count: i32) -> i32;
    fn GetWindowTextW(h_wnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
    fn IsWindowVisible(h_wnd: HWND) -> BOOL;
    fn GetWindowRect(h_wnd: HWND, lp_rect: *mut RECT) -> BOOL;
    fn MonitorFromWindow(hwnd: HWND, dw_flags: u32) -> HANDLE;
    fn GetMonitorInfoW(h_monitor: HANDLE, lpmi: *mut MONITORINFO) -> BOOL;
    fn SetWindowPos(
        h_wnd: HWND,
        h_wnd_insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> BOOL;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn LoadImageW(
        hinst: HANDLE,
        name: *const u16,
        ty: u32,
        cx: i32,
        cy: i32,
        fu_load: u32,
    ) -> HANDLE;
    fn SendMessageW(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize;
}

const IMAGE_ICON: u32 = 1;
const LR_DEFAULTCOLOR: u32 = 0;
const WM_SETICON: u32 = 0x0080;
const ICON_SMALL: usize = 0;
const ICON_BIG: usize = 1;
const SM_CXSMICON: i32 = 49;
const SM_CYSMICON: i32 = 50;

/// 把 exe 内嵌的图标资源（ID=1）设置到窗口标题栏和任务栏
fn apply_own_icon(hwnd: HWND) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let res_id = 1usize as *const u16; // MAKEINTRESOURCEW(1)
        let big = LoadImageW(hinst, res_id, IMAGE_ICON, 0, 0, LR_DEFAULTCOLOR);
        if !big.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, big as isize);
        }
        let small = LoadImageW(
            hinst,
            res_id,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );
        if !small.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small as isize);
        }
    }
}

struct OwnWinCtx {
    pid: u32,
    wnd: HWND,
}

extern "system" fn find_own_window_proc(hwnd: HWND, lparam: isize) -> BOOL {
    unsafe {
        let ctx = &mut *(lparam as *mut OwnWinCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.pid && IsWindowVisible(hwnd) != 0 {
            let mut title = [0u16; 256];
            GetWindowTextW(hwnd, title.as_mut_ptr(), 256);
            if !from_wide(&title).is_empty() {
                ctx.wnd = hwnd;
                return 0; // 找到本进程的主窗口，停止枚举
            }
        }
    }
    1
}

/// 把本进程的主窗口移动到所在显示器工作区（去掉任务栏）的水平+垂直正中位置。
/// 窗口尚未创建/不可见时返回 false（调用方下一帧重试）。
pub fn center_own_window() -> bool {
    unsafe {
        let mut ctx = OwnWinCtx {
            pid: GetCurrentProcessId(),
            wnd: std::ptr::null_mut(),
        };
        EnumWindows(find_own_window_proc, &mut ctx as *mut OwnWinCtx as isize);
        let hwnd = ctx.wnd;
        if hwnd.is_null() {
            return false;
        }
        apply_own_icon(hwnd);
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        // DWM 可见边界（去掉 Win10/11 窗口四周不可见的缩放边框），失败则退回 GetWindowRect
        let mut vis: RECT = std::mem::zeroed();
        let has_vis = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut vis as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        ) == 0
            && vis.right - vis.left > 0
            && vis.bottom - vis.top > 0;
        let w = if has_vis {
            vis.right - vis.left
        } else {
            rect.right - rect.left
        };
        let h = if has_vis {
            vis.bottom - vis.top
        } else {
            rect.bottom - rect.top
        };
        if w <= 0 || h <= 0 {
            return false;
        }
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cb_size = std::mem::size_of::<MONITORINFO>() as u32;
        let work = if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
            mi.rc_work
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        };
        let work_w = work.right - work.left;
        let work_h = work.bottom - work.top;
        if work_w <= 0 || work_h <= 0 {
            return false;
        }
        let vis_x = work.left + (work_w - w) / 2;
        let vis_y = work.top + (work_h - h) / 2;
        let (x, y) = if has_vis {
            (
                vis_x - (vis.left - rect.left),
                vis_y - (vis.top - rect.top),
            )
        } else {
            (vis_x, vis_y)
        };
        if x == rect.left && y == rect.top {
            return true;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: HWND,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> isize;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        hkey: HKEY,
        lp_sub_key: *const u16,
        lp_value: *const u16,
        dw_flags: u32,
        pdw_type: *mut u32,
        pv_data: *mut c_void,
        pcb_data: *mut u32,
    ) -> i32;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// 枚举进程，返回 (pid, 进程名)
pub fn list_processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dw_size = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                out.push((pe.th32_process_id, from_wide(&pe.sz_exe_file)));
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

pub fn find_process(name: &str) -> Option<u32> {
    let target = name.to_ascii_lowercase();
    list_processes()
        .into_iter()
        .find(|(_, n)| n.to_ascii_lowercase() == target)
        .map(|(p, _)| p)
}

/// 目标进程是否加载了名字包含 needle 的模块（忽略大小写）
#[allow(dead_code)]
pub fn module_loaded(pid: u32, needle: &str) -> bool {
    let needle = needle.to_ascii_lowercase();
    let mut found = false;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut me: MODULEENTRY32W = std::mem::zeroed();
        me.dw_size = std::mem::size_of::<MODULEENTRY32W>() as u32;
        if Module32FirstW(snap, &mut me) != 0 {
            loop {
                let name = from_wide(&me.sz_module).to_ascii_lowercase();
                if name.contains(&needle) {
                    found = true;
                    break;
                }
                if Module32NextW(snap, &mut me) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    found
}

struct EnumCtx {
    pid: u32,
    found: bool,
}

extern "system" fn enum_wnd_proc(hwnd: HWND, lparam: isize) -> BOOL {
    unsafe {
        let ctx = &mut *(lparam as *mut EnumCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.pid && IsWindowVisible(hwnd) != 0 {
            let mut cls = [0u16; 128];
            GetClassNameW(hwnd, cls.as_mut_ptr(), 128);
            let mut title = [0u16; 256];
            GetWindowTextW(hwnd, title.as_mut_ptr(), 256);
            let c = from_wide(&cls);
            let t = from_wide(&title);
            if c.eq_ignore_ascii_case("grcWindow") || !t.is_empty() {
                ctx.found = true;
            }
        }
    }
    1
}

/// 进程是否已有可见的顶层窗口（GTA 的窗口类为 grcWindow，或任意带标题的可见窗口）
pub fn has_visible_window(pid: u32) -> bool {
    let mut ctx = EnumCtx { pid, found: false };
    unsafe {
        EnumWindows(enum_wnd_proc, &mut ctx as *mut EnumCtx as isize);
    }
    ctx.found
}

struct ConsoleCtx {
    found: bool,
}

extern "system" fn enum_yimmenu_proc(hwnd: HWND, lparam: isize) -> BOOL {
    unsafe {
        let ctx = &mut *(lparam as *mut ConsoleCtx);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut cls = [0u16; 128];
        GetClassNameW(hwnd, cls.as_mut_ptr(), 128);
        let c = from_wide(&cls).to_ascii_lowercase();
        let is_console = c == "consolewindowclass"
            || c == "cascadia_hosting_window_class"
            || c == "pseudoconsolewindow";
        if !is_console {
            return 1;
        }
        let mut title = [0u16; 512];
        GetWindowTextW(hwnd, title.as_mut_ptr(), 512);
        let t = from_wide(&title).to_ascii_lowercase();
        // YimMenu V2 注入成功后会创建标题为 “YimMenuV2” 的控制台窗口（本地化版本可能带后缀）
        if t.contains("yimmenu") {
            ctx.found = true;
            return 0;
        }
    }
    1
}

/// 是否存在 YimMenu V2 创建的窗口（注入成功后会出现标题含 “YimMenu” 的 “YimMenuV2” 控制台窗口）
pub fn has_yimmenu_console(_game_pid: u32) -> bool {
    let mut ctx = ConsoleCtx { found: false };
    unsafe {
        EnumWindows(enum_yimmenu_proc, &mut ctx as *mut ConsoleCtx as isize);
    }
    ctx.found
}

/// ShellExecuteW，返回是否成功（>32）
pub fn shell_execute(verb: Option<&str>, file: &str, params: Option<&str>, dir: Option<&str>) -> bool {
    let w_verb = verb.map(wide);
    let w_file = wide(file);
    let w_params = params.map(wide);
    let w_dir = dir.map(wide);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            w_verb.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            w_file.as_ptr(),
            w_params.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            w_dir.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    r > 32
}

fn reg_get(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let w_sub = wide(subkey);
    let w_val = wide(value);
    let mut size: u32 = 0;
    unsafe {
        let rc = RegGetValueW(
            root,
            w_sub.as_ptr(),
            w_val.as_ptr(),
            RRF_RT_REG_SZ_EXPAND,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        );
        if rc != 0 && rc != ERROR_MORE_DATA {
            return None;
        }
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize + 1) / 2 + 1];
        let mut cb = (buf.len() * 2) as u32;
        let rc = RegGetValueW(
            root,
            w_sub.as_ptr(),
            w_val.as_ptr(),
            RRF_RT_REG_SZ_EXPAND,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void,
            &mut cb,
        );
        if rc != 0 {
            return None;
        }
        Some(from_wide(&buf))
    }
}

pub fn reg_get_hkcu(subkey: &str, value: &str) -> Option<String> {
    reg_get(HKEY_CURRENT_USER, subkey, value)
}

pub fn reg_get_hklm(subkey: &str, value: &str) -> Option<String> {
    reg_get(HKEY_LOCAL_MACHINE, subkey, value)
}

/// 把 Windows 路径的盘符统一为大写（如 `d:\steam\...` → `D:\steam\...`）
pub fn upper_drive(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    let b = s.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_lowercase() {
        let mut out = String::with_capacity(s.len());
        out.push(b[0].to_ascii_uppercase() as char);
        out.push_str(&s[1..]);
        return PathBuf::from(out);
    }
    p
}

pub fn process_image_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        if ok != 0 && size > 0 {
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
        } else {
            None
        }
    }
}