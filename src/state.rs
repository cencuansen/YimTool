//! 共享状态与后台工作流

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::game::{self, Assets, CleanupResult};
use crate::i18n::{self, t, tf};
use crate::steam::{self, SteamInfo};
use crate::win;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepStatus {
    Pending,
    Running,
    Ok,
    Warn,
    Fail,
    Skip,
}

#[derive(Clone)]
pub struct Step {
    /// i18n key（如 "step.deploy_fsl"）：界面每次渲染时按当前语言生成标题，
    /// 这样切换语言后已显示的步骤名也会立刻跟着变
    pub key: String,
    /// `{name}` 占位符参数（注入步骤的菜单名）
    pub arg: Option<String>,
    pub status: StepStatus,
    pub detail: String,
}

impl Step {
    pub fn pending(key: impl Into<String>) -> Self {
        Step {
            key: key.into(),
            arg: None,
            status: StepStatus::Pending,
            detail: String::new(),
        }
    }

    pub fn pending_arg(key: impl Into<String>, arg: impl Into<String>) -> Self {
        Step {
            key: key.into(),
            arg: Some(arg.into()),
            status: StepStatus::Pending,
            detail: String::new(),
        }
    }

    /// 按当前界面语言生成步骤标题
    pub fn title(&self) -> String {
        match &self.arg {
            Some(a) => tf(&self.key, &[("name", a)]),
            None => t(&self.key),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Err,
    Info,
}

/// 部署到游戏目录的 WINMM.dll 异常：消失（被杀软隔离/删除）或被替换
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FslLoss {
    Missing,
    Changed,
}

/// 界面日志行：优先保存 i18n key + 参数，渲染时按当前语言生成，
/// 这样切换语言后历史日志也能跟着变成新语言；没有 key 的动态文本走 retranslate 兜底。
#[derive(Clone)]
pub struct LogLine {
    /// "[HH:MM:SS] " 时间戳前缀
    pub prefix: String,
    key: Option<String>,
    args: Vec<(String, String)>,
    text: String,
}

impl LogLine {
    pub fn render(&self) -> String {
        let body = match &self.key {
            Some(k) => i18n::tv(k, &self.args),
            None => i18n::retranslate(&self.text),
        };
        format!("{}{}", self.prefix, body)
    }

    /// 纯文本（落盘、调试用）
    pub fn text(&self) -> &str {
        &self.text
    }
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub at: Instant,
}

impl Toast {
    pub fn new(kind: ToastKind, text: impl Into<String>) -> Self {
        Toast {
            text: text.into(),
            kind,
            at: Instant::now(),
        }
    }
}

#[derive(Clone, Default)]
pub struct ResStatus {
    pub winmm: Option<u64>,
    pub xenos: Option<u64>,
    pub menu: Option<(String, u64)>,
}

#[derive(Clone)]
pub struct Shared {
    pub game_dir: Option<PathBuf>,
    pub game_source: String,
    pub game_pid: Option<u32>,
    pub be_running: bool,
    pub steam: SteamInfo,
    pub res: ResStatus,
    pub phase: Phase,
    pub steps: Vec<Step>,
    pub logs: Vec<LogLine>,
    pub toast: Option<Toast>,
    pub deployed: bool,
    pub steam_busy: bool,
    /// 是否正在执行 Xenos 注入（防重复点击）
    pub injecting: bool,
    /// 本次会话是否已通过本程序启动过游戏（「清理并恢复」的前提）
    pub launched_by_tool: bool,
    /// 通过本程序启动的游戏进程是否已经退出
    pub game_exited: bool,
    /// 是否正在执行「清理并恢复」
    pub cleaning: bool,
    /// 游戏目录是否存在需要清理的 WINMM.dll（含本工具备份）
    pub winmm_present: bool,
    /// 是否检测到 YimMenu 控制台窗口（菜单已注入完成）
    pub menu_console: bool,
    /// 是否检测到游戏可见窗口（「注入菜单」按钮的启用条件）
    pub game_window: bool,
    /// Defender 排除项检查结果（None = 未检查 / 读取失败）；Some(true) = 游戏目录已在排除项中
    pub defender_excluded: Option<bool>,
    /// 正在检查或写入 Defender 排除项
    pub defender_busy: bool,
    /// Defender 检查/写入失败时的错误说明（空 = 无错误）
    pub defender_note: String,
    /// 部署后的 WINMM.dll 是否已异常丢失/被替换（None = 正常）
    pub fsl_lost: Option<FslLoss>,
    /// 日志落盘目录（<exe 目录>\logs），为空则不写文件
    pub log_dir: PathBuf,
    pub cancel: Arc<AtomicBool>,
}

pub fn default_steps() -> Vec<Step> {
    vec![
        Step::pending("step.deploy_fsl"),
        Step::pending("step.check_steam"),
        Step::pending("step.launch_game"),
        Step::pending("step.wait_window"),
        Step::pending("step.inject_manual"),
    ]
}

pub fn new_shared() -> Shared {
    Shared {
        game_dir: None,
        game_source: String::new(),
        game_pid: None,
        be_running: false,
        steam: SteamInfo::default(),
        res: ResStatus::default(),
        phase: Phase::Idle,
        steps: default_steps(),
        logs: Vec::new(),
        toast: None,
        deployed: false,
        steam_busy: false,
        injecting: false,
        launched_by_tool: false,
        game_exited: false,
        cleaning: false,
        winmm_present: false,
        menu_console: false,
        game_window: false,
        defender_excluded: None,
        defender_busy: false,
        defender_note: String::new(),
        fsl_lost: None,
        log_dir: PathBuf::new(),
        cancel: Arc::new(AtomicBool::new(false)),
    }
}

pub fn now_unix_plus8() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        + 8 * 3600
}

pub fn now_hms() -> String {
    let secs = now_unix_plus8();
    format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

/// 当前日期（UTC+8）：YYYY-MM-DD
pub fn now_date() -> String {
    let days = (now_unix_plus8() / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// 当日日志文件：<log_dir>\YYYY-MM-DD.log
pub fn log_file_path(log_dir: &Path) -> PathBuf {
    log_dir.join(format!("{}.log", now_date()))
}

/// 追加一行到当天的日志文件（失败时静默忽略，不影响主流程）
pub fn append_log_line(log_dir: &Path, line: &str) {
    if log_dir.as_os_str().is_empty() {
        return;
    }
    if fs::create_dir_all(log_dir).is_err() {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file_path(log_dir))
    {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

/// 当前时间（本地时区不依赖外部库，仅用 UTC+8）；同时写入界面日志与落盘日志文件
pub fn log(sh: &Arc<Mutex<Shared>>, msg: impl AsRef<str>) {
    push_log(
        sh,
        LogLine {
            prefix: String::new(),
            key: None,
            args: Vec::new(),
            text: msg.as_ref().to_string(),
        },
    );
}

/// 写入一条可随界面语言重译的日志（key 形式）
pub fn logk(sh: &Arc<Mutex<Shared>>, key: &str) {
    push_log(
        sh,
        LogLine {
            prefix: String::new(),
            key: Some(key.to_string()),
            args: Vec::new(),
            text: t(key),
        },
    );
}

/// 写入一条可随界面语言重译的日志（key + 参数形式）
pub fn logkf(sh: &Arc<Mutex<Shared>>, key: &str, args: &[(&str, &str)]) {
    let owned: Vec<(String, String)> = args
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    push_log(
        sh,
        LogLine {
            prefix: String::new(),
            key: Some(key.to_string()),
            args: owned,
            text: tf(key, args),
        },
    );
}

fn push_log(sh: &Arc<Mutex<Shared>>, mut line: LogLine) {
    let (hms, date) = (now_hms(), now_date());
    line.prefix = format!("[{hms}] ");
    let body = line.text().to_string();
    let file_line = format!("[{date} {hms}] {body}");
    let log_dir = match sh.lock() {
        Ok(mut g) => {
            g.logs.push(line);
            if g.logs.len() > 400 {
                let cut = g.logs.len() - 400;
                g.logs.drain(0..cut);
            }
            g.log_dir.clone()
        }
        Err(_) => return,
    };
    append_log_line(&log_dir, &file_line);
}

pub fn set_step(sh: &Arc<Mutex<Shared>>, idx: usize, status: StepStatus, detail: impl Into<String>) {
    if let Ok(mut g) = sh.lock() {
        if let Some(s) = g.steps.get_mut(idx) {
            s.status = status;
            s.detail = detail.into();
        }
    }
}

/// 把步骤列表恢复为初始「待执行」状态（游戏退出、清理并恢复完成后调用）
pub fn reset_steps(sh: &Arc<Mutex<Shared>>) {
    if let Ok(mut g) = sh.lock() {
        if g.phase == Phase::Running || g.injecting || g.cleaning {
            return;
        }
        g.steps = default_steps();
        g.phase = Phase::Idle;
    }
}

pub fn set_toast(sh: &Arc<Mutex<Shared>>, kind: ToastKind, text: impl Into<String>) {
    if let Ok(mut g) = sh.lock() {
        g.toast = Some(Toast::new(kind, text));
    }
}

fn fail(sh: &Arc<Mutex<Shared>>, idx: usize, msg: impl Into<String>) {
    let msg = msg.into();
    set_step(sh, idx, StepStatus::Fail, msg.clone());
    log(sh, format!("✖ {msg}"));
    set_toast(sh, ToastKind::Err, msg);
    if let Ok(mut g) = sh.lock() {
        g.phase = Phase::Failed;
    }
}

fn cancel_flow(sh: &Arc<Mutex<Shared>>) {
    logk(sh, "state.cancel.log");
    set_toast(sh, ToastKind::Info, t("state.cancel.toast"));
    if let Ok(mut g) = sh.lock() {
        g.phase = Phase::Idle;
        g.cancel.store(false, Ordering::Relaxed);
        for s in g.steps.iter_mut() {
            if s.status == StepStatus::Running {
                s.status = StepStatus::Skip;
                s.detail = t("state.cancel.detail");
            }
        }
    }
}

pub fn mb(size: u64) -> f64 {
    size as f64 / (1024.0 * 1024.0)
}

/// 检查游戏目录里的 WINMM.dll 状态：缺失 / 大小与资源不一致 / 正常
fn check_fsl(game_dir: &Path, res: &Path) -> Option<FslLoss> {
    let dst = game_dir.join("WINMM.dll");
    match fs::metadata(&dst) {
        Ok(m) => {
            let want = fs::metadata(res).map(|x| x.len()).unwrap_or(0);
            if want > 0 && m.len() != want {
                Some(FslLoss::Changed)
            } else {
                None
            }
        }
        Err(_) => Some(FslLoss::Missing),
    }
}

/// 启动流程启动后台看护：定时确认游戏目录里的 WINMM.dll 仍然存在且大小正确。
/// 杀软隔离/删除该文件后立即写日志、弹提示并把 `fsl_lost` 置位，启动流程在下个检查点会中止。
pub fn spawn_fsl_watchdog(sh: Arc<Mutex<Shared>>, game_dir: PathBuf, res: PathBuf) {
    std::thread::spawn(move || {
        // 复制刚结束时文件可能还在写，先等一小段时间
        sleep(Duration::from_millis(1500));
        loop {
            let (phase, pid, cleaning, lost, injected) = match sh.lock() {
                Ok(g) => (g.phase, g.game_pid, g.cleaning, g.fsl_lost, g.menu_console),
                Err(_) => return,
            };
            // 用户主动清理后不再看护；已报过异常也停止
            if cleaning || lost.is_some() {
                return;
            }
            // 菜单注入完成（WINMM.dll 已随游戏加载进进程）后即可停止看护
            if injected {
                return;
            }
            // 流程结束且游戏已不在运行：无需继续看护
            if phase != Phase::Running && pid.is_none() {
                return;
            }
            if let Some(loss) = check_fsl(&game_dir, &res) {
                let p = game_dir.display().to_string();
                let msg = match loss {
                    FslLoss::Missing => tf("fsl.lost_missing", &[("p", &p)]),
                    FslLoss::Changed => tf("fsl.lost_changed", &[("p", &p)]),
                };
                if let Ok(mut g) = sh.lock() {
                    g.fsl_lost = Some(loss);
                }
                log(&sh, format!("✖ {msg}"));
                set_toast(&sh, ToastKind::Err, msg);
                return;
            }
            sleep(Duration::from_secs(1));
        }
    });
}

/// 若已检测到 WINMM.dll 丢失/被替换，则把部署步骤标记失败并结束流程
fn fsl_lost_fail(sh: &Arc<Mutex<Shared>>) -> bool {
    let lost = match sh.lock() {
        Ok(g) => g.fsl_lost,
        Err(_) => None,
    };
    match lost {
        Some(loss) => {
            let msg = match loss {
                FslLoss::Missing => t("state.err.fsl_missing"),
                FslLoss::Changed => t("state.err.fsl_changed"),
            };
            fail(sh, 0, msg);
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 启动流程：部署 FSL → 检查 Steam 参数 → 启动游戏 → 等待游戏窗口出现
// （注入由用户通过「注入」按钮手动触发）
// ---------------------------------------------------------------------------

pub fn run_launch_flow(sh: Arc<Mutex<Shared>>, assets: Assets) {
    let cancel = { sh.lock().unwrap().cancel.clone() };
    cancel.store(false, Ordering::Relaxed);
    {
        let mut g = sh.lock().unwrap();
        g.phase = Phase::Running;
        g.logs.clear();
        g.steps = vec![
            Step::pending("step.deploy_fsl"),
            Step::pending("step.check_steam"),
            Step::pending("step.launch_game"),
            Step::pending("step.wait_window"),
            Step::pending_arg("step.inject_named_manual", assets.menu_name.clone()),
        ];
        g.fsl_lost = None;
    }
    logk(&sh, "state.flow.start");

    // ---- 0. 部署 FSL ----
    let game_dir = {
        let mut g = sh.lock().unwrap();
        g.steps[0].status = StepStatus::Running;
        g.game_dir.clone()
    };
    let Some(game_dir) = game_dir else {
        fail(&sh, 0, t("block.no_game_dir"));
        return;
    };
    if !assets.winmm.is_file() {
        fail(
            &sh,
            0,
            tf("game.err.missing_fsl", &[("p", &assets.winmm.display().to_string())]),
        );
        return;
    }
    // 强制要求：游戏目录必须已在安全中心白名单中，否则不复制、不启动（避免 WINMM.dll 被拦截/隔离）
    match crate::defender::is_excluded(&game_dir) {
        Ok(true) => {}
        Ok(false) => {
            fail(&sh, 0, t("state.err.not_whitelisted"));
            return;
        }
        Err(e) => {
            fail(&sh, 0, tf("state.err.whitelist_check", &[("e", &e)]));
            return;
        }
    }
    set_step(&sh, 0, StepStatus::Running, t("state.deploy.copying"));
    match game::deploy_fsl(&assets.winmm, &game_dir) {
        Ok(info) => {
            if let Ok(mut g) = sh.lock() {
                g.deployed = true;
            }
            let size = format!("{:.1}", mb(info.size));
            let detail = if info.already {
                tf("state.deploy.already", &[("size", &size)])
            } else if info.backup {
                tf("state.deploy.copied_backup", &[("size", &size)])
            } else {
                tf("state.deploy.copied", &[("size", &size)])
            };
            log(&sh, &detail);
            set_step(&sh, 0, StepStatus::Ok, detail);
        }
        Err(e) => {
            fail(&sh, 0, e);
            return;
        }
    }
    // 复制完成后启动看护：定时确认 WINMM.dll 仍在游戏目录（被杀软隔离/删除立即提示并中止启动）
    spawn_fsl_watchdog(sh.clone(), game_dir.clone(), assets.winmm.clone());
    if fsl_lost_fail(&sh) {
        return;
    }
    if cancel.load(Ordering::Relaxed) {
        cancel_flow(&sh);
        return;
    }

    // ---- 1. 检查 Steam 启动参数 ----
    set_step(&sh, 1, StepStatus::Running, t("state.steam.reading"));
    let st = steam::detect();
    if let Ok(mut g) = sh.lock() {
        g.steam = st.clone();
    }
    if st.nobattleye_ok {
        let who = st
            .account
            .as_ref()
            .map(|a| a.account_name.clone())
            .unwrap_or_default();
        let detail = tf("state.steam.ok_account", &[("who", &who)]);
        log(&sh, &detail);
        set_step(&sh, 1, StepStatus::Ok, detail);
    } else {
        let reason = if let Some(err) = &st.error {
            err.clone()
        } else if let Some(v) = &st.launch_value {
            tf("state.steam.current_lacks", &[("v", v)])
        } else {
            t("state.steam.not_configured")
        };
        fail(&sh, 1, tf("state.steam.fail_suffix", &[("reason", &reason)]));
        return;
    }
    if fsl_lost_fail(&sh) {
        return;
    }
    if cancel.load(Ordering::Relaxed) {
        cancel_flow(&sh);
        return;
    }

    // ---- 2. 启动游戏 ----
    let existing_pid = win::find_process(game::GAME_PROC);
    if let Some(pid) = existing_pid {
        let pids = pid.to_string();
        logkf(&sh, "state.game.already_running_log", &[("pid", &pids)]);
        set_step(
            &sh,
            2,
            StepStatus::Skip,
            tf("state.game.already_running_detail", &[("pid", &pids)]),
        );
    } else {
        set_step(&sh, 2, StepStatus::Running, t("state.game.launching"));
        match steam::launch_game(st.dir.as_deref()) {
            Ok(()) => {
                logk(&sh, "state.game.launch_sent_log");
                set_step(&sh, 2, StepStatus::Ok, t("state.game.launch_ok_detail"));
            }
            Err(e) => {
                fail(&sh, 2, e);
                return;
            }
        }
    }
    if fsl_lost_fail(&sh) {
        return;
    }
    if cancel.load(Ordering::Relaxed) {
        cancel_flow(&sh);
        return;
    }

    // ---- 3. 等待进程 ----
    set_step(&sh, 3, StepStatus::Running, t("state.wait.proc"));
    let wait_start = Instant::now();
    let mut pid = existing_pid;
    while pid.is_none() {
        if fsl_lost_fail(&sh) {
            return;
        }
        if cancel.load(Ordering::Relaxed) {
            cancel_flow(&sh);
            return;
        }
        pid = win::find_process(game::GAME_PROC);
        if pid.is_some() {
            break;
        }
        if wait_start.elapsed() > Duration::from_secs(240) {
            fail(&sh, 3, t("state.wait.proc_timeout"));
            return;
        }
        sleep(Duration::from_millis(500));
    }
    let pid = pid.unwrap();
    if let Ok(mut g) = sh.lock() {
        g.game_pid = Some(pid);
        // 记录：游戏已通过本程序启动，之后退出即可「清理并恢复」
        g.launched_by_tool = true;
        g.game_exited = false;
    }
    logkf(&sh, "state.proc.detected", &[("pid", &pid.to_string())]);
    if win::find_process(game::BE_PROC).is_some() {
        logk(&sh, "state.proc.be_warn");
    }

    // ---- 3b. 等待游戏窗口出现（出现后流程结束，注入由用户手动触发） ----
    set_step(&sh, 3, StepStatus::Running, t("state.wait.window"));
    let win_start = Instant::now();
    loop {
        if fsl_lost_fail(&sh) {
            return;
        }
        if cancel.load(Ordering::Relaxed) {
            cancel_flow(&sh);
            return;
        }
        if win::find_process(game::GAME_PROC).is_none() {
            if let Ok(mut g) = sh.lock() {
                g.game_pid = None;
            }
            fail(&sh, 3, t("state.err.proc_exited"));
            return;
        }
        if win::has_visible_window(pid) {
            break;
        }
        if win_start.elapsed() > Duration::from_secs(180) {
            fail(&sh, 3, t("state.err.window_timeout"));
            return;
        }
        sleep(Duration::from_millis(250));
    }
    let elapsed = win_start.elapsed().as_secs().to_string();
    let detail = tf(
        "state.window.detected",
        &[("pid", &pid.to_string()), ("elapsed", &elapsed)],
    );
    log(&sh, &detail);
    set_step(&sh, 3, StepStatus::Ok, detail);
    logk(&sh, "state.flow.done_log");
    set_toast(&sh, ToastKind::Ok, t("state.flow.done_toast"));
    if let Ok(mut g) = sh.lock() {
        g.phase = Phase::Done;
    }
}

// ---------------------------------------------------------------------------
// Steam 启动参数自动配置
// ---------------------------------------------------------------------------

pub fn run_configure_steam(sh: Arc<Mutex<Shared>>) {
    {
        let mut g = sh.lock().unwrap();
        if g.steam_busy {
            return;
        }
        g.steam_busy = true;
    }
    logk(&sh, "state.cfg.start");
    let result: Result<String, String> = (|| {
        let st = steam::detect();
        if st.nobattleye_ok {
            return Ok(t("state.cfg.already"));
        }
        let dir = st.dir.clone().ok_or_else(|| t("state.cfg.err_no_dir"))?;
        let acc = st.account.clone().ok_or_else(|| t("state.cfg.err_no_acc"))?;
        if !acc.localconfig.is_file() {
            return Err(tf("state.cfg.err_no_lc", &[("p", &acc.localconfig.display().to_string())]));
        }
        let was_running = win::find_process("steam.exe").is_some();
        if was_running {
            logk(&sh, "state.cfg.shutdown");
            if !steam::shutdown_steam(&dir) {
                return Err(t("state.cfg.shutdown_fail"));
            }
            logk(&sh, "state.cfg.steam_exited");
        }
        let (changed, value) = steam::write_launch_option(&acc.localconfig)?;
        let val_txt = if value.is_empty() { t("common.empty") } else { value.clone() };
        logkf(&sh, "state.cfg.wrote", &[("v", &val_txt)]);
        if was_running {
            logk(&sh, "state.cfg.restarting");
            if steam::start_steam(&dir) {
                logk(&sh, "state.cfg.restarted");
            } else {
                logk(&sh, "state.cfg.restart_fail");
            }
        }
        let after = steam::detect();
        if after.nobattleye_ok {
            Ok(if changed {
                t("state.cfg.ok_written")
            } else {
                t("state.cfg.ok_verified")
            })
        } else {
            Err(t("state.cfg.verify_fail"))
        }
    })();
    let st2 = steam::detect();
    {
        let mut g = sh.lock().unwrap();
        g.steam = st2;
        g.steam_busy = false;
    }
    match result {
        Ok(msg) => {
            log(&sh, &msg);
            set_toast(&sh, ToastKind::Ok, msg);
        }
        Err(e) => {
            log(&sh, format!("✖ {e}"));
            set_toast(&sh, ToastKind::Err, e);
        }
    }
}

// ---------------------------------------------------------------------------
// 手动注入（用户点击「注入」按钮）
// ---------------------------------------------------------------------------

pub fn run_inject(sh: Arc<Mutex<Shared>>, assets: Assets) {
    let pid = {
        let mut g = match sh.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.injecting {
            return;
        }
        if g.phase == Phase::Running {
            g.toast = Some(Toast::new(ToastKind::Info, t("state.inject.busy")));
            return;
        }
        let Some(pid) = win::find_process(game::GAME_PROC) else {
            g.toast = Some(Toast::new(ToastKind::Err, t("state.inject.no_proc")));
            return;
        };
        g.injecting = true;
        g.phase = Phase::Running;
        // 第 5 步标记为运行中；若之前步骤为空（如刚打开程序直接注入）则重建步骤
        if g.steps.len() < 5 {
            g.steps = default_steps();
        }
        let s = &mut g.steps[4];
        s.key = "step.inject_named".to_string();
        s.arg = Some(assets.menu_name.clone());
        s.status = StepStatus::Running;
        s.detail = tf("state.inject.running", &[("pid", &pid.to_string())]);
        pid
    };
    logkf(
        &sh,
        "state.inject.log",
        &[
            ("name", &assets.menu_name),
            ("pid", &pid.to_string()),
        ],
    );
    let outcome = game::inject(&assets, pid);
    if outcome.ok {
        let (status, kind) = if outcome.verified {
            (StepStatus::Ok, ToastKind::Ok)
        } else {
            (StepStatus::Warn, ToastKind::Info)
        };
        log(&sh, &outcome.message);
        set_step(&sh, 4, status, outcome.message.clone());
        set_toast(&sh, kind, outcome.message);
        if let Ok(mut g) = sh.lock() {
            g.phase = Phase::Done;
            g.injecting = false;
        }
    } else {
        fail(&sh, 4, outcome.message);
        if let Ok(mut g) = sh.lock() {
            g.injecting = false;
        }
    }
}

// ---------------------------------------------------------------------------
// 清理并恢复（用户点击「清理并恢复」按钮并确认后执行）
// 删除游戏目录残留的 WINMM.dll（有备份则恢复），并移除 Steam 启动参数 -nobattleye
// ---------------------------------------------------------------------------

pub fn run_cleanup_restore(sh: Arc<Mutex<Shared>>, assets: Assets, exe: PathBuf) {
    {
        let mut g = match sh.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if g.cleaning {
            return;
        }
        if win::find_process(game::GAME_PROC).is_some() {
            g.toast = Some(Toast::new(ToastKind::Err, t("state.clean.err_running")));
            return;
        }
        g.cleaning = true;
    }
    logk(&sh, "state.clean.start");
    let mut ok_msgs: Vec<String> = Vec::new();
    let mut err_msgs: Vec<String> = Vec::new();

    // 1) 游戏目录残留的 WINMM.dll
    let game_dir = match sh.lock() {
        Ok(g) => g.game_dir.clone(),
        Err(_) => None,
    };
    match game_dir {
        None => logk(&sh, "state.clean.no_game_dir"),
        Some(dir) => match game::cleanup_winmm(&dir, &assets.winmm, true, &exe) {
            CleanupResult::Nothing => logk(&sh, "state.clean.nothing"),
            CleanupResult::Removed { restored_backup } => {
                let msg = if restored_backup {
                    t("state.clean.removed_backup")
                } else {
                    t("state.clean.removed")
                };
                log(&sh, &msg);
                ok_msgs.push(msg);
                if let Ok(mut g) = sh.lock() {
                    g.deployed = false;
                }
            }
            CleanupResult::LockedWatcherSpawned => {
                let msg = t("state.clean.watcher");
                log(&sh, &msg);
                ok_msgs.push(msg);
            }
            CleanupResult::Failed(e) => {
                let msg = tf("state.clean.fail", &[("e", &e)]);
                log(&sh, format!("✖ {msg}"));
                err_msgs.push(msg);
            }
        },
    }

    // 2) Steam 启动参数 -nobattleye
    let st = steam::detect();
    if !st.nobattleye_ok {
        logk(&sh, "state.clean.steam_none");
    } else {
        match (&st.dir, &st.account) {
            (Some(dir), Some(acc)) if acc.localconfig.is_file() => {
                let dir = dir.clone();
                let lc = acc.localconfig.clone();
                let was_running = win::find_process("steam.exe").is_some();
                let mut fail_msg: Option<String> = None;
                if was_running {
                    logk(&sh, "state.cfg.shutdown");
                    if steam::shutdown_steam(&dir) {
                        logk(&sh, "state.cfg.steam_exited");
                    } else {
                        fail_msg = Some(t("state.cfg.shutdown_fail"));
                    }
                }
                if fail_msg.is_none() {
                    match steam::write_remove_launch_option(&lc) {
                        Ok((changed, value)) => {
                            let val_txt = if value.is_empty() { t("common.empty") } else { value.clone() };
                            logkf(&sh, "state.clean.steam_removed", &[("v", &val_txt)]);
                            if was_running {
                                logk(&sh, "state.cfg.restarting");
                                if steam::start_steam(&dir) {
                                    logk(&sh, "state.cfg.restarted");
                                } else {
                                    logk(&sh, "state.cfg.restart_fail");
                                }
                            }
                            let after = steam::detect();
                            if after.nobattleye_ok {
                                fail_msg = Some(t("state.clean.steam_verify_fail"));
                            } else if changed {
                                ok_msgs.push(t("state.clean.steam_ok"));
                            } else {
                                logk(&sh, "state.clean.steam_nochange");
                            }
                        }
                        Err(e) => fail_msg = Some(e),
                    }
                }
                if let Some(e) = fail_msg {
                    let msg = tf("state.clean.steam_fail", &[("e", &e)]);
                    log(&sh, format!("✖ {msg}"));
                    err_msgs.push(msg);
                }
            }
            _ => {
                let e = st
                    .error
                    .clone()
                    .unwrap_or_else(|| t("state.clean.steam_noacc"));
                let msg = tf("state.clean.steam_cannot", &[("e", &e)]);
                log(&sh, format!("✖ {msg}"));
                err_msgs.push(msg);
            }
        }
    }

    let st2 = steam::detect();
    if let Ok(mut g) = sh.lock() {
        g.steam = st2;
        g.cleaning = false;
        g.launched_by_tool = false;
        g.game_exited = false;
        g.fsl_lost = None;
    }
    // 清理完成：步骤列表回到初始待执行状态，避免残留上一次的进度信息
    reset_steps(&sh);
    logk(&sh, "state.clean.done_log");
    let sep = t("common.sep");
    if err_msgs.is_empty() {
        let msg = if ok_msgs.is_empty() {
            t("state.clean.done_nothing")
        } else {
            tf("state.clean.done_ok", &[("items", &ok_msgs.join(&sep))])
        };
        log(&sh, &msg);
        set_toast(&sh, ToastKind::Ok, msg);
    } else {
        let msg = tf("state.clean.done_err", &[("items", &err_msgs.join(&sep))]);
        log(&sh, &msg);
        set_toast(&sh, ToastKind::Err, msg);
    }
}

// ---------------------------------------------------------------------------
// 退出清理
// ---------------------------------------------------------------------------

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 退出时静默移除 Steam 启动参数 -nobattleye（由后台隐藏子进程 `--silent-steam-cleanup` 执行）。
/// 若 Steam 正在运行，会先正常关闭 Steam、写回 localconfig.vdf、再重启 Steam，使修改生效。
pub fn silent_steam_cleanup(log_dir: &Path) {
    let w = |msg: &str| {
        append_log_line(
            log_dir,
            &format!(
                "[{} {}] {}",
                now_date(),
                now_hms(),
                tf("state.exit.steam_prefix", &[("msg", msg)])
            ),
        )
    };
    let st = steam::detect();
    if !st.nobattleye_ok {
        w(&t("state.sc.none"));
        return;
    }
    let Some(dir) = st.dir.clone() else {
        w(&t("state.sc.no_dir"));
        return;
    };
    let Some(acc) = st.account.clone() else {
        w(&t("state.sc.no_acc"));
        return;
    };
    if !acc.localconfig.is_file() {
        w(&t("state.sc.no_lc"));
        return;
    }
    let was_running = win::find_process("steam.exe").is_some();
    if was_running {
        w(&t("state.sc.shutdown"));
        if !steam::shutdown_steam(&dir) {
            w(&t("state.sc.shutdown_fail"));
            return;
        }
        w(&t("state.sc.exited"));
    }
    match steam::write_remove_launch_option(&acc.localconfig) {
        Ok((changed, value)) => {
            let val_txt = if value.is_empty() { t("common.empty") } else { value.clone() };
            w(&tf("state.sc.removed", &[("v", &val_txt)]));
            if was_running {
                w(&t("state.sc.restarting"));
                if steam::start_steam(&dir) {
                    w(&t("state.sc.restarted"));
                } else {
                    w(&t("state.sc.restart_fail"));
                }
            }
            let after = steam::detect();
            if after.nobattleye_ok {
                w(&t("state.sc.verify_fail"));
            } else if changed {
                w(&t("state.sc.done"));
            } else {
                w(&t("state.sc.nochange"));
            }
        }
        Err(e) => w(&tf("state.sc.fail", &[("e", &e)])),
    }
}

/// 程序退出时调用：静默删除部署在游戏目录的 WINMM.dll（被占用则交给 --watch-delete 守护进程），
/// 并在后台静默移除 Steam 启动参数 -nobattleye（--silent-steam-cleanup 隐藏子进程），无需用户确认。
#[allow(dead_code)]
pub fn cleanup_on_exit(sh: &Shared, assets: &Assets, exe: &Path) -> String {
    sh.cancel.store(true, Ordering::Relaxed);

    // 游戏仍在运行：不执行任何静默清理（不删除 WINMM.dll，也不改动 Steam 启动参数），
    // 留给下次打开程序后正常处理（「清理并恢复」或再次关闭时的退出清理）。
    if win::find_process(game::GAME_PROC).is_some() {
        let msg = t("state.exit.skip_running");
        append_log_line(
            &sh.log_dir,
            &format!(
                "[{} {}] {}",
                now_date(),
                now_hms(),
                tf("state.exit.winmm_prefix", &[("msg", &msg)])
            ),
        );
        return msg;
    }

    // 清理 work 目录中的临时文件
    let _ = fs::remove_file(assets.work_dir.join("inject_profile.xpr"));
    let _ = fs::remove_dir(&assets.work_dir);

    let msg = match sh.game_dir.clone() {
        None => t("state.exit.no_dir"),
        Some(dir) => match game::cleanup_winmm(&dir, &assets.winmm, sh.deployed, exe) {
            CleanupResult::Nothing => t("state.exit.nothing"),
            CleanupResult::Removed { restored_backup } => {
                if restored_backup {
                    t("state.exit.removed_backup")
                } else {
                    t("state.exit.removed")
                }
            }
            CleanupResult::LockedWatcherSpawned => t("state.exit.locked"),
            CleanupResult::Failed(e) => tf("state.exit.fail", &[("e", &e)]),
        },
    };
    append_log_line(
        &sh.log_dir,
        &format!(
            "[{} {}] {}",
            now_date(),
            now_hms(),
            tf("state.exit.winmm_prefix", &[("msg", &msg)])
        ),
    );

    // Steam 启动参数 -nobattleye：需等待 Steam 退出/重启，交给后台隐藏子进程静默完成
    let steam_msg = if sh.steam.nobattleye_ok {
        let spawned = Command::new(exe)
            .arg("--silent-steam-cleanup")
            .arg(&sh.log_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok();
        if spawned {
            t("state.exit.steam_spawned")
        } else {
            t("state.exit.steam_spawn_fail")
        }
    } else {
        t("state.exit.steam_none")
    };
    append_log_line(
        &sh.log_dir,
        &format!(
            "[{} {}] {}",
            now_date(),
            now_hms(),
            tf("state.exit.steam_prefix", &[("msg", &steam_msg)])
        ),
    );

    tf(
        "state.exit.summary",
        &[("winmm", &msg), ("steam", &steam_msg)],
    )
}