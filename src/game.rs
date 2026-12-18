//! 游戏目录检测、FSL 部署/清理、Xenos 注入

use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};
use crate::steam;
use crate::win;

pub const GAME_PROC: &str = "GTA5_Enhanced.exe";
pub const BE_PROC: &str = "GTA5_Enhanced_BE.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// 资源定位
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Assets {
    pub base: PathBuf,
    /// resources/fsl/WINMM.dll
    pub winmm: PathBuf,
    /// resources/injector/Xenos64.exe
    pub xenos: PathBuf,
    /// resources/menu/YimMenuV2-CN.dll（默认），若不存在则取 menu 目录下第一个 dll
    pub menu_dll: PathBuf,
    pub menu_name: String,
    /// 临时工作目录（注入 profile 等）
    pub work_dir: PathBuf,
}

pub fn assets_from_exe(exe: &Path) -> Assets {
    let base = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let res = base.join("resources");
    let menu_dir = res.join("menu");
    let mut menu_dll = menu_dir.join("YimMenuV2-CN.dll");
    if !menu_dll.is_file() {
        if let Ok(rd) = fs::read_dir(&menu_dir) {
            let mut names: Vec<PathBuf> = rd
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .map(|e| e.to_string_lossy().eq_ignore_ascii_case("dll"))
                            .unwrap_or(false)
                })
                .collect();
            names.sort();
            if let Some(first) = names.into_iter().next() {
                menu_dll = first;
            }
        }
    }
    let menu_name = menu_dll
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "YimMenuV2-CN.dll".into());
    Assets {
        winmm: res.join("fsl").join("WINMM.dll"),
        xenos: res.join("injector").join("Xenos64.exe"),
        menu_dll,
        menu_name,
        work_dir: base.join("work"),
        base,
    }
}

// ---------------------------------------------------------------------------
// 游戏目录检测
// ---------------------------------------------------------------------------

fn valid_game_dir(p: &Path) -> bool {
    p.join(GAME_PROC).is_file()
}

/// 返回 (目录, 来源说明)。override 为用户手动指定的目录。返回的目录盘符统一为大写。
pub fn detect_game_dir(over: Option<&Path>, steam_dir: Option<&Path>) -> (Option<PathBuf>, String) {
    let (dir, source) = detect_game_dir_raw(over, steam_dir);
    (dir.map(win::upper_drive), source)
}

fn detect_game_dir_raw(over: Option<&Path>, steam_dir: Option<&Path>) -> (Option<PathBuf>, String) {
    if let Some(o) = over {
        if valid_game_dir(o) {
            return (Some(o.to_path_buf()), t("src.manual"));
        }
    }

    // 1. 运行中的游戏进程（最可靠的实时来源）
    if let Some(pid) = win::find_process(GAME_PROC) {
        if let Some(exe) = win::process_image_path(pid) {
            if let Some(dir) = exe.parent() {
                if valid_game_dir(dir) {
                    return (Some(dir.to_path_buf()), t("src.process"));
                }
            }
        }
    }

    // 2. Steam 库清单：libraryfolders.vdf + appmanifest_3240220.acf
    if let Some(sd) = steam_dir {
        if let Some(d) = steam::game_dir_from_steam(sd) {
            return (Some(d), t("src.steam"));
        }
    }

    // 3. Rockstar 注册表（部分安装方式会写入）
    for key in [
        "SOFTWARE\\WOW6432Node\\Rockstar Games\\Grand Theft Auto V Enhanced",
        "SOFTWARE\\Rockstar Games\\Grand Theft Auto V Enhanced",
    ] {
        for val in ["InstallFolderSteam", "InstallFolderEpic", "InstallFolder"] {
            if let Some(p) = win::reg_get_hklm(key, val) {
                let pb = PathBuf::from(p);
                if valid_game_dir(&pb) {
                    return (Some(pb), t("src.registry"));
                }
            }
        }
    }

    // 4. 常见路径扫描
    let mut guesses: Vec<PathBuf> = Vec::new();
    // 所有 Steam 库目录下的 common
    if let Some(sd) = steam_dir {
        for lib in steam::steam_libraries(sd) {
            guesses.push(lib.join("steamapps").join("common").join("Grand Theft Auto V Enhanced"));
        }
    }
    for drive in ["C", "D", "E", "F", "G", "H"] {
        for sub in [
            "SteamLibrary",
            "Steam",
            "Games",
            "Program Files (x86)\\Steam",
            "Program Files\\Steam",
        ] {
            guesses.push(PathBuf::from(format!(
                "{drive}:\\{sub}\\steamapps\\common\\Grand Theft Auto V Enhanced"
            )));
        }
        for sub in ["Program Files\\Epic Games", "Program Files (x86)\\Epic Games", "Epic Games"] {
            guesses.push(PathBuf::from(format!("{drive}:\\{sub}\\GTAVEnhanced")));
        }
    }
    for g in guesses {
        if valid_game_dir(&g) {
            return (Some(g), t("src.scan"));
        }
    }

    (None, String::new())
}

// ---------------------------------------------------------------------------
// FSL 部署 / 清理
// ---------------------------------------------------------------------------

pub fn files_equal(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut ba = vec![0u8; 65536];
    let mut bb = vec![0u8; 65536];
    loop {
        let na = match fa.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match fb.read(&mut bb) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if ba[..na] != bb[..nb] {
            return false;
        }
    }
}

pub struct DeployInfo {
    pub already: bool,
    pub backup: bool,
    pub size: u64,
}

/// 复制文件，失败时短暂重试（杀软扫描/占用释放后通常即可成功）。
/// 返回最后一次的错误说明。
fn copy_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    let mut last = String::new();
    for i in 0..3 {
        match fs::copy(src, dst) {
            Ok(_) => return Ok(()),
            Err(e) => {
                last = e.to_string();
                if i < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(600));
                }
            }
        }
    }
    Err(tf("game.err.copy_failed", &[("e", &last)]))
}

/// 把 FSL 的 WINMM.dll 部署进游戏目录；若目标已存在且内容不同，先备份为 WINMM.dll.yimtool.bak
pub fn deploy_fsl(src: &Path, game_dir: &Path) -> Result<DeployInfo, String> {
    if !src.is_file() {
        return Err(tf("game.err.missing_fsl", &[("p", &src.display().to_string())]));
    }
    let dst = game_dir.join("WINMM.dll");
    let size = fs::metadata(src).map_err(|e| e.to_string())?.len();
    if dst.is_file() {
        if files_equal(src, &dst) {
            return Ok(DeployInfo {
                already: true,
                backup: false,
                size,
            });
        }
        let bak = game_dir.join("WINMM.dll.yimtool.bak");
        if bak.exists() {
            let _ = fs::remove_file(&bak);
        }
        fs::rename(&dst, &bak).map_err(|e| {
            tf("game.err.backup_failed", &[("e", &e.to_string())])
        })?;
        copy_with_retry(src, &dst)?;
        return Ok(DeployInfo {
            already: false,
            backup: true,
            size,
        });
    }
    copy_with_retry(src, &dst)?;
    Ok(DeployInfo {
        already: false,
        backup: false,
        size,
    })
}

pub enum CleanupResult {
    Nothing,
    Removed { restored_backup: bool },
    LockedWatcherSpawned,
    Failed(String),
}

/// 删除部署在游戏目录的 WINMM.dll（被占用时启动 --watch-delete 守护进程延迟删除）。
/// eligible 规则：本次会话部署过 / 存在我们创建的备份 / 文件内容与 FSL 资源一致。
pub fn cleanup_winmm(game_dir: &Path, res_winmm: &Path, session_deployed: bool, exe: &Path) -> CleanupResult {
    let dst = game_dir.join("WINMM.dll");
    let bak = game_dir.join("WINMM.dll.yimtool.bak");
    if !dst.exists() {
        if bak.exists() {
            if fs::rename(&bak, &dst).is_ok() {
                return CleanupResult::Removed {
                    restored_backup: true,
                };
            }
        }
        return CleanupResult::Nothing;
    }
    let eligible = session_deployed || bak.exists() || files_equal(&dst, res_winmm);
    if !eligible {
        return CleanupResult::Nothing;
    }
    match fs::remove_file(&dst) {
        Ok(_) => {
            let restored_backup = if bak.exists() {
                fs::rename(&bak, &dst).is_ok()
            } else {
                false
            };
            CleanupResult::Removed { restored_backup }
        }
        Err(_) => {
            // 被游戏进程占用：启动隐藏守护进程，等文件解锁后立即删除
            let spawned = std::process::Command::new(exe)
                .arg("--watch-delete")
                .arg(game_dir)
                .arg(res_winmm)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok();
            if spawned {
                CleanupResult::LockedWatcherSpawned
            } else {
                CleanupResult::Failed(t("game.err.locked_no_proc"))
            }
        }
    }
}

/// 守护模式：等待游戏退出释放 WINMM.dll 后删除，并恢复备份
pub fn watch_delete(game_dir: &Path, _res_winmm: &Path) {
    let dst = game_dir.join("WINMM.dll");
    let bak = game_dir.join("WINMM.dll.yimtool.bak");
    let t0 = Instant::now();
    loop {
        if !dst.exists() {
            if bak.exists() {
                let _ = fs::rename(&bak, &dst);
            }
            return;
        }
        if fs::remove_file(&dst).is_ok() {
            if bak.exists() {
                let _ = fs::rename(&bak, &dst);
            }
            return;
        }
        if t0.elapsed() > Duration::from_secs(8 * 3600) {
            return;
        }
        sleep(Duration::from_millis(1500));
    }
}

/// 供界面手动“移除 FSL”使用：强制删除（同样处理占用）(已废弃，保留备用)
#[allow(dead_code)]
pub fn remove_fsl(game_dir: &Path, res_winmm: &Path, exe: &Path) -> CleanupResult {
    let dst = game_dir.join("WINMM.dll");
    if !dst.exists() {
        return CleanupResult::Nothing;
    }
    cleanup_winmm(game_dir, res_winmm, true, exe)
}

// ---------------------------------------------------------------------------
// Xenos 注入
// ---------------------------------------------------------------------------

pub struct InjectOutcome {
    pub ok: bool,
    pub verified: bool,
    pub message: String,
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn build_profile(menu_dll: &Path, proc_name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<XenosConfig>\n\
\t<imagePath>{}</imagePath>\n\
\t<manualMapFlags>0</manualMapFlags>\n\
\t<procName>{}</procName>\n\
\t<hijack>0</hijack>\n\
\t<unlink>0</unlink>\n\
\t<erasePE>0</erasePE>\n\
\t<close>0</close>\n\
\t<krnHandle>0</krnHandle>\n\
\t<injIndef>0</injIndef>\n\
\t<processMode>0</processMode>\n\
\t<injectMode>0</injectMode>\n\
\t<delay>0</delay>\n\
\t<period>0</period>\n\
\t<skip>0</skip>\n\
\t<procCmdLine/>\n\
\t<initRoutine/>\n\
\t<initArgs/>\n\
</XenosConfig>\n",
        xml_escape(&menu_dll.to_string_lossy()),
        xml_escape(proc_name)
    )
}

/// 调用 Xenos64.exe --run <profile> 注入 YimMenu DLL，并用模块列表验证是否加载成功
pub fn inject(assets: &Assets, pid: u32) -> InjectOutcome {
    if !assets.xenos.is_file() {
        return InjectOutcome {
            ok: false,
            verified: false,
            message: tf("game.inject.missing_xenos", &[("p", &assets.xenos.display().to_string())]),
        };
    }
    if !assets.menu_dll.is_file() {
        return InjectOutcome {
            ok: false,
            verified: false,
            message: tf("game.inject.missing_menu", &[("p", &assets.menu_dll.display().to_string())]),
        };
    }
    let xenos_dir = assets
        .xenos
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    if let Err(e) = fs::create_dir_all(&assets.work_dir) {
        return InjectOutcome {
            ok: false,
            verified: false,
            message: tf("game.inject.workdir_failed", &[("e", &e.to_string())]),
        };
    }
    let profile = assets.work_dir.join("inject_profile.xpr");
    if let Err(e) = fs::write(&profile, build_profile(&assets.menu_dll, GAME_PROC)) {
        return InjectOutcome {
            ok: false,
            verified: false,
            message: tf("game.inject.profile_failed", &[("e", &e.to_string())]),
        };
    }

    // Xenos 把日志写到“当前工作目录/Xenos.log”，这里以 injector 目录为工作目录
    let log_path = xenos_dir.join("Xenos.log");
    let log_before = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);

    let spawn = std::process::Command::new(&assets.xenos)
        .arg("--run")
        .arg(&profile)
        .current_dir(&xenos_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawn {
        Ok(c) => c,
        Err(e) => {
            let hint = if e.raw_os_error() == Some(740) {
                t("game.inject.admin_hint")
            } else {
                String::new()
            };
            return InjectOutcome {
                ok: false,
                verified: false,
                message: tf(
                    "game.inject.spawn_failed",
                    &[("e", &e.to_string()), ("hint", &hint)],
                ),
            };
        }
    };

    let t0 = Instant::now();
    let mut exit_code: Option<i32> = None;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                exit_code = st.code();
                break;
            }
            Ok(None) => {}
            Err(_) => break,
        }
        if t0.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            return InjectOutcome {
                ok: false,
                verified: false,
                message: t("game.inject.timeout"),
            };
        }
        sleep(Duration::from_millis(100));
    }

    // 读取 Xenos 新写入的日志
    let log_new = {
        let data = fs::read(&log_path).unwrap_or_default();
        let slice = if data.len() > log_before as usize && log_before > 0 {
            &data[log_before as usize..]
        } else {
            &data[..]
        };
        String::from_utf8_lossy(slice).to_string()
    };
    let menu_lc = assets.menu_name.to_ascii_lowercase();
    let injected = log_new.contains("Injecting image")
        && log_new.to_ascii_lowercase().contains(&menu_lc);
    let failed_line = log_new
        .lines()
        .find(|l| l.contains("Failed to inject") || l.contains("Can not attach") || l.contains("Please select valid process"))
        .map(|s| s.trim().to_string());

    // 验证：目标进程模块列表中是否出现菜单 DLL
    let mut verified = false;
    for _ in 0..15 {
        if win::module_loaded(pid, &assets.menu_name) {
            verified = true;
            break;
        }
        sleep(Duration::from_millis(400));
    }

    let _ = fs::remove_file(&profile);

    if let Some(line) = failed_line {
        return InjectOutcome {
            ok: false,
            verified: false,
            message: tf("game.inject.log_failed", &[("line", &line)]),
        };
    }
    if verified {
        return InjectOutcome {
            ok: true,
            verified: true,
            message: tf(
                "game.inject.ok_verified",
                &[
                    ("name", &assets.menu_name),
                    ("pid", &pid.to_string()),
                ],
            ),
        };
    }
    if injected {
        let code = exit_code.map(|c| c.to_string()).unwrap_or_else(|| "?".into());
        return InjectOutcome {
            ok: true,
            verified: false,
            message: tf("game.inject.ok_unverified", &[("code", &code)]),
        };
    }
    let code = exit_code.map(|c| c.to_string()).unwrap_or_else(|| "?".into());
    let log_txt = if log_new.trim().is_empty() {
        t("game.inject.log_none")
    } else {
        t("game.inject.log_read")
    };
    InjectOutcome {
        ok: false,
        verified: false,
        message: tf("game.inject.no_signal", &[("code", &code), ("log", &log_txt)]),
    }
}