//! Steam 相关：安装目录、账号、游戏目录解析、-nobattleye 启动参数读写

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};
use crate::win;

pub const APP_ID: &str = "3240220"; // Grand Theft Auto V Enhanced
const STEAMID64_BASE: u64 = 76561197960265728;

// ---------------------------------------------------------------------------
// 极简 VDF 解析器（只读）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn items(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(v) => v,
            _ => &[],
        }
    }
}

fn skip_ws(c: &[char], i: &mut usize) {
    loop {
        while *i < c.len() && c[*i].is_whitespace() {
            *i += 1;
        }
        if *i + 1 < c.len() && c[*i] == '/' && c[*i + 1] == '/' {
            while *i < c.len() && c[*i] != '\n' {
                *i += 1;
            }
        } else {
            break;
        }
    }
}

fn read_token(c: &[char], i: &mut usize) -> String {
    skip_ws(c, i);
    let mut s = String::new();
    if *i < c.len() && c[*i] == '"' {
        *i += 1;
        while *i < c.len() {
            let ch = c[*i];
            if ch == '\\' && *i + 1 < c.len() {
                let nx = c[*i + 1];
                match nx {
                    'n' => s.push('\n'),
                    't' => s.push('\t'),
                    other => s.push(other),
                }
                *i += 2;
                continue;
            }
            if ch == '"' {
                *i += 1;
                break;
            }
            s.push(ch);
            *i += 1;
        }
    } else {
        while *i < c.len() && !c[*i].is_whitespace() && c[*i] != '{' && c[*i] != '}' {
            s.push(c[*i]);
            *i += 1;
        }
    }
    s
}

fn parse_obj(c: &[char], i: &mut usize) -> Vdf {
    let mut items: Vec<(String, Vdf)> = Vec::new();
    loop {
        skip_ws(c, i);
        if *i >= c.len() {
            break;
        }
        if c[*i] == '}' {
            *i += 1;
            break;
        }
        if c[*i] == '{' {
            *i += 1;
            let v = parse_obj(c, i);
            items.push((String::new(), v));
            continue;
        }
        let key = read_token(c, i);
        skip_ws(c, i);
        if *i >= c.len() {
            break;
        }
        let val = if c[*i] == '{' {
            *i += 1;
            parse_obj(c, i)
        } else {
            Vdf::Str(read_token(c, i))
        };
        if !key.is_empty() {
            items.push((key, val));
        }
    }
    Vdf::Obj(items)
}

/// 解析 VDF 文本，返回最外层键名内部的键值集合
pub fn parse_vdf(text: &str) -> Vdf {
    let c: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    skip_ws(&c, &mut i);
    if i >= c.len() {
        return Vdf::Obj(vec![]);
    }
    if c[i] == '{' {
        i += 1;
        return parse_obj(&c, &mut i);
    }
    let _root_key = read_token(&c, &mut i);
    skip_ws(&c, &mut i);
    if i < c.len() && c[i] == '{' {
        i += 1;
        parse_obj(&c, &mut i)
    } else {
        Vdf::Obj(vec![])
    }
}

// ---------------------------------------------------------------------------
// 数据结构
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct AccountInfo {
    pub steamid64: String,
    pub account_id: String,
    pub account_name: String,
    pub persona: String,
    pub localconfig: PathBuf,
}

#[derive(Clone, Default)]
pub struct SteamInfo {
    pub dir: Option<PathBuf>,
    pub running: bool,
    pub account: Option<AccountInfo>,
    pub launch_value: Option<String>,
    pub nobattleye_ok: bool,
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// 路径 / 账号
// ---------------------------------------------------------------------------

pub fn steam_dir() -> Option<PathBuf> {
    if let Some(p) = win::reg_get_hkcu("Software\\Valve\\Steam", "SteamPath") {
        let pb = win::upper_drive(PathBuf::from(p.replace('/', "\\")));
        if pb.join("steam.exe").is_file() || pb.join("Steam.exe").is_file() {
            return Some(pb);
        }
    }
    if let Some(pid) = win::find_process("steam.exe") {
        if let Some(exe) = win::process_image_path(pid) {
            if let Some(dir) = exe.parent() {
                return Some(win::upper_drive(dir.to_path_buf()));
            }
        }
    }
    None
}

fn read_active_account(steam_dir: &Path) -> Option<AccountInfo> {
    let text = fs::read_to_string(steam_dir.join("config").join("loginusers.vdf")).ok()?;
    let users = parse_vdf(&text);
    let auto_user = win::reg_get_hkcu("Software\\Valve\\Steam", "AutoLoginUser").unwrap_or_default();

    struct C {
        sid: String,
        account: String,
        persona: String,
        most_recent: bool,
        auto_login: bool,
    }
    let mut cands: Vec<C> = Vec::new();
    for (sid, obj) in users.items() {
        let account = obj
            .get("AccountName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let persona = obj
            .get("PersonaName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let most_recent = obj
            .get("MostRecent")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            == "1";
        let auto_login = obj
            .get("AutoLogin")
            .and_then(|v| v.as_str())
            .unwrap_or("0")
            == "1";
        cands.push(C {
            sid: sid.clone(),
            account,
            persona,
            most_recent,
            auto_login,
        });
    }
    if cands.is_empty() {
        return None;
    }
    let pick = cands
        .iter()
        .find(|c| c.most_recent)
        .or_else(|| {
            cands
                .iter()
                .find(|c| c.auto_login && c.account.eq_ignore_ascii_case(&auto_user))
        })
        .or_else(|| cands.iter().find(|c| c.auto_login))
        .or_else(|| cands.first())?;

    let sid64: u64 = pick.sid.parse().ok()?;
    let account_id = sid64.checked_sub(STEAMID64_BASE)?;
    let localconfig = steam_dir
        .join("userdata")
        .join(account_id.to_string())
        .join("config")
        .join("localconfig.vdf");
    Some(AccountInfo {
        steamid64: pick.sid.clone(),
        account_id: account_id.to_string(),
        account_name: pick.account.clone(),
        persona: pick.persona.clone(),
        localconfig,
    })
}

// ---------------------------------------------------------------------------
// localconfig.vdf 行级读写（保留原格式）
// ---------------------------------------------------------------------------

fn indent_of(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

/// 该行是否恰好是 `"<key>"`（键名忽略大小写，如 localconfig 中是 "Apps"）
fn line_is_key(line: &str, key: &str) -> bool {
    let t = line.trim();
    t.len() >= 2
        && t.starts_with('"')
        && t.ends_with('"')
        && t[1..t.len() - 1].eq_ignore_ascii_case(key)
}

/// 返回 (键所在行, '{' 所在行, '}' 所在行)
fn find_block(lines: &[String], from: usize, to: usize, key: &str) -> Option<(usize, usize, usize)> {
    let mut i = from;
    while i < to {
        if line_is_key(&lines[i], key) {
            let mut j = i + 1;
            while j < to && lines[j].trim().is_empty() {
                j += 1;
            }
            if j < to && lines[j].trim() == "{" {
                let open = j;
                let close = match_brace(lines, open, to)?;
                return Some((i, open, close));
            }
        }
        i += 1;
    }
    None
}

fn match_brace(lines: &[String], open: usize, to: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, line) in lines.iter().enumerate().take(to).skip(open) {
        for ch in line.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// 从形如 `\t"Key"\t\t"Value"` 的行里取出 (key, value, key 后的分隔符)
fn parse_kv_line(line: &str) -> Option<(String, String, String)> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('"') {
        return None;
    }
    let c: Vec<char> = trimmed.chars().collect();
    let mut i = 0usize;
    let key = read_token(&c, &mut i);
    // 计算 key 结束到 value 开始之间的分隔符
    let after_key_idx: usize = trimmed
        .char_indices()
        .nth(i)
        .map(|(b, _)| b)
        .unwrap_or(trimmed.len());
    let rest = &trimmed[after_key_idx..];
    let qpos = rest.find('"')?;
    let sep = rest[..qpos].to_string();
    let j = after_key_idx + qpos;
    let c2: Vec<char> = trimmed[j..].chars().collect();
    let mut k = 0usize;
    let value = read_token(&c2, &mut k);
    Some((key, value, sep))
}

fn escape_vdf_value(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn has_nobattleye(value: &str) -> bool {
    value
        .split_whitespace()
        .any(|t| t.eq_ignore_ascii_case("-nobattleye"))
}

/// 在 localconfig 文本中查找 APP_ID 的 LaunchOptions 值
pub fn find_launch_options(lines: &[String], app_id: &str) -> Option<String> {
    let (_, apps_open, apps_close) = find_block(lines, 0, lines.len(), "apps")?;
    let (_, app_open, app_close) = find_block(lines, apps_open + 1, apps_close, app_id)?;
    for line in lines.iter().take(app_close).skip(app_open + 1) {
        if let Some((k, v, _)) = parse_kv_line(line) {
            if k == "LaunchOptions" {
                return Some(v);
            }
        }
    }
    None
}

/// 纯文本变换：确保 APP_ID 的 LaunchOptions 含 -nobattleye。
/// 返回 (新文本, 是否修改, 新值)
pub fn ensure_launch_option(text: &str, app_id: &str) -> Result<(String, bool, String), String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let ends_with_nl = text.ends_with('\n');
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if ends_with_nl {
        lines.pop();
    }

    let (_, apps_open, apps_close) = find_block(&lines, 0, lines.len(), "apps")
        .ok_or_else(|| t("steam.err.no_apps_node"))?;
    let app_block = find_block(&lines, apps_open + 1, apps_close, app_id);

    let changed;
    let final_value;
    match app_block {
        Some((_, app_open, app_close)) => {
            // 查找已有的 LaunchOptions 行
            let mut found: Option<(usize, String)> = None;
            for (idx, line) in lines.iter().enumerate().take(app_close).skip(app_open + 1) {
                if let Some((k, v, _)) = parse_kv_line(line) {
                    if k == "LaunchOptions" {
                        found = Some((idx, v));
                        break;
                    }
                }
            }
            match found {
                Some((idx, cur)) => {
                    if has_nobattleye(&cur) {
                        return Ok((text.to_string(), false, cur));
                    }
                    let new_val = if cur.trim().is_empty() {
                        "-nobattleye".to_string()
                    } else {
                        format!("{} -nobattleye", cur.trim_end())
                    };
                    let orig = lines[idx].clone();
                    let (_, _, sep) = parse_kv_line(&orig).unwrap();
                    let ind = indent_of(&orig).to_string();
                    lines[idx] = format!("{ind}\"LaunchOptions\"{sep}\"{}\"", escape_vdf_value(&new_val));
                    changed = true;
                    final_value = new_val;
                }
                None => {
                    // 在 app 块 '{' 之后插入
                    let app_key_indent = lines
                        .iter()
                        .take(app_close)
                        .enumerate()
                        .find(|(_, l)| line_is_key(l, app_id))
                        .map(|(_, l)| indent_of(l).to_string())
                        .unwrap_or_default();
                    let child = format!("{app_key_indent}\t");
                    let new_line = format!("{child}\"LaunchOptions\"\t\t\"-nobattleye\"");
                    lines.insert(app_open + 1, new_line);
                    changed = true;
                    final_value = "-nobattleye".to_string();
                }
            }
        }
        None => {
            // 整个 app 块都不存在：在 apps 块结束前插入
            let apps_key_indent = lines
                .iter()
                .take(apps_close)
                .enumerate()
                .find(|(_, l)| line_is_key(l, "apps"))
                .map(|(_, l)| indent_of(l).to_string())
                .unwrap_or_default();
            let child = format!("{apps_key_indent}\t");
            let block = vec![
                format!("{child}\"{app_id}\""),
                format!("{child}{{"),
                format!("{child}\t\"LaunchOptions\"\t\t\"-nobattleye\""),
                format!("{child}}}"),
            ];
            let close = apps_close;
            for (n, l) in block.into_iter().enumerate() {
                lines.insert(close + n, l);
            }
            changed = true;
            final_value = "-nobattleye".to_string();
        }
    }

    let mut new_text = lines.join(eol);
    if ends_with_nl {
        new_text.push_str(eol);
    }
    Ok((new_text, changed, final_value))
}

/// 写入启动参数（先备份 localconfig.vdf.yimtool.bak）。返回 (是否修改, 当前值)
pub fn write_launch_option(localconfig: &Path) -> Result<(bool, String), String> {
    let text = fs::read_to_string(localconfig)
        .map_err(|e| tf("steam.err.read_local", &[("p", &localconfig.display().to_string()), ("e", &e.to_string())]))?;
    let (new_text, changed, value) = ensure_launch_option(&text, APP_ID)?;
    if changed {
        let bak = localconfig.with_file_name("localconfig.vdf.yimtool.bak");
        let _ = fs::copy(localconfig, &bak);
        let tmp = localconfig.with_file_name("localconfig.vdf.yimtool.tmp");
        fs::write(&tmp, new_text.as_bytes())
            .map_err(|e| tf("steam.err.tmp_write", &[("e", &e.to_string())]))?;
        fs::rename(&tmp, localconfig)
            .or_else(|_| fs::write(localconfig, new_text.as_bytes()))
            .map_err(|e| tf("steam.err.write_back", &[("e", &e.to_string())]))?;
    }
    Ok((changed, value))
}

/// 纯文本变换：从 APP_ID 的 LaunchOptions 中移除 -nobattleye（其他参数保留）。
/// 返回 (新文本, 是否修改, 新值)
pub fn remove_nobattleye(text: &str, app_id: &str) -> Result<(String, bool, String), String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let ends_with_nl = text.ends_with('\n');
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if ends_with_nl {
        lines.pop();
    }

    let Some((_, apps_open, apps_close)) = find_block(&lines, 0, lines.len(), "apps") else {
        return Ok((text.to_string(), false, String::new()));
    };
    let Some((_, app_open, app_close)) = find_block(&lines, apps_open + 1, apps_close, app_id) else {
        return Ok((text.to_string(), false, String::new()));
    };
    let mut found: Option<(usize, String)> = None;
    for (idx, line) in lines.iter().enumerate().take(app_close).skip(app_open + 1) {
        if let Some((k, v, _)) = parse_kv_line(line) {
            if k == "LaunchOptions" {
                found = Some((idx, v));
                break;
            }
        }
    }
    let Some((idx, cur)) = found else {
        return Ok((text.to_string(), false, String::new()));
    };
    if !has_nobattleye(&cur) {
        return Ok((text.to_string(), false, cur));
    }
    let new_val: String = cur
        .split_whitespace()
        .filter(|t| !t.eq_ignore_ascii_case("-nobattleye"))
        .collect::<Vec<_>>()
        .join(" ");
    let orig = lines[idx].clone();
    let (_, _, sep) = parse_kv_line(&orig).unwrap();
    let ind = indent_of(&orig).to_string();
    lines[idx] = format!("{ind}\"LaunchOptions\"{sep}\"{}\"", escape_vdf_value(&new_val));

    let mut new_text = lines.join(eol);
    if ends_with_nl {
        new_text.push_str(eol);
    }
    Ok((new_text, true, new_val))
}

/// 从 localconfig.vdf 移除 -nobattleye（先备份 .yimtool.bak）。返回 (是否修改, 新值)
pub fn write_remove_launch_option(localconfig: &Path) -> Result<(bool, String), String> {
    let text = fs::read_to_string(localconfig)
        .map_err(|e| tf("steam.err.read_local", &[("p", &localconfig.display().to_string()), ("e", &e.to_string())]))?;
    let (new_text, changed, value) = remove_nobattleye(&text, APP_ID)?;
    if changed {
        let bak = localconfig.with_file_name("localconfig.vdf.yimtool.bak");
        let _ = fs::copy(localconfig, &bak);
        let tmp = localconfig.with_file_name("localconfig.vdf.yimtool.tmp");
        fs::write(&tmp, new_text.as_bytes())
            .map_err(|e| tf("steam.err.tmp_write", &[("e", &e.to_string())]))?;
        fs::rename(&tmp, localconfig)
            .or_else(|_| fs::write(localconfig, new_text.as_bytes()))
            .map_err(|e| tf("steam.err.write_back", &[("e", &e.to_string())]))?;
    }
    Ok((changed, value))
}

// ---------------------------------------------------------------------------
// 检测 / 启动 / 关闭
// ---------------------------------------------------------------------------

pub fn detect() -> SteamInfo {
    let mut info = SteamInfo::default();
    info.running = win::find_process("steam.exe").is_some();
    let Some(dir) = steam_dir() else {
        info.error = Some(t("steam.err.no_dir"));
        return info;
    };
    info.dir = Some(dir.clone());
    let Some(acc) = read_active_account(&dir) else {
        info.error = Some(t("steam.err.no_account"));
        return info;
    };
    if !acc.localconfig.is_file() {
        info.error = Some(tf(
            "steam.err.no_localconfig",
            &[("p", &acc.localconfig.display().to_string())],
        ));
        info.account = Some(acc);
        return info;
    }
    match fs::read_to_string(&acc.localconfig) {
        Ok(text) => {
            let lines: Vec<String> = text
                .split('\n')
                .map(|l| l.trim_end_matches('\r').to_string())
                .collect();
            match find_launch_options(&lines, APP_ID) {
                Some(v) => {
                    info.nobattleye_ok = has_nobattleye(&v);
                    info.launch_value = Some(v);
                }
                None => {
                    info.nobattleye_ok = false;
                    info.launch_value = None;
                }
            }
        }
        Err(e) => info.error = Some(tf("steam.err.read_localconfig", &[("e", &e.to_string())])),
    }
    info.account = Some(acc);
    info
}

/// 正常关闭 Steam（等待进程退出），返回是否已退出
pub fn shutdown_steam(steam_dir: &Path) -> bool {
    if win::find_process("steam.exe").is_none() {
        return true;
    }
    let exe = steam_dir.join("Steam.exe");
    let _ = win::shell_execute(
        Some("open"),
        &exe.to_string_lossy(),
        Some("-shutdown"),
        Some(&steam_dir.to_string_lossy()),
    );
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(35) {
        if win::find_process("steam.exe").is_none() {
            sleep(Duration::from_millis(1200));
            // 等待残留子进程收尾
            if win::find_process("steam.exe").is_none() {
                return true;
            }
        }
        sleep(Duration::from_millis(400));
    }
    false
}

/// 以普通用户权限（通过 explorer 代理）启动 Steam
pub fn start_steam(steam_dir: &Path) -> bool {
    if win::find_process("steam.exe").is_some() {
        return true;
    }
    let exe = steam_dir.join("Steam.exe");
    if !exe.is_file() {
        return false;
    }
    let _ = std::process::Command::new("explorer.exe").arg(&exe).spawn();
    let t0 = Instant::now();
    let mut launched = false;
    while t0.elapsed() < Duration::from_secs(20) {
        if win::find_process("steam.exe").is_some() {
            launched = true;
            break;
        }
        sleep(Duration::from_millis(400));
    }
    if !launched {
        launched = win::shell_execute(None, &exe.to_string_lossy(), None, Some(&steam_dir.to_string_lossy()));
    }
    if launched {
        sleep(Duration::from_secs(3));
    }
    launched
}

/// 通过 Steam 启动 GTA V 增强版（使用已保存的启动参数）
pub fn launch_game(steam_dir: Option<&Path>) -> Result<(), String> {
    if win::find_process("steam.exe").is_none() {
        let dir = steam_dir
            .ok_or_else(|| t("steam.err.not_running_no_dir"))?
            .to_path_buf();
        if !start_steam(&dir) {
            return Err(t("steam.err.cannot_start"));
        }
    }
    let url = format!("steam://rungameid/{APP_ID}");
    if win::shell_execute(None, &url, None, None) {
        Ok(())
    } else {
        Err(tf("steam.err.launch_url", &[("url", &url)]))
    }
}

// ---------------------------------------------------------------------------
// 游戏目录解析（Steam 清单）
// ---------------------------------------------------------------------------

pub fn steam_libraries(steam_dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![steam_dir.to_path_buf()];
    let vdf = steam_dir.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(&vdf) {
        let root = parse_vdf(&text);
        for (_, v) in root.items() {
            let p = match v {
                Vdf::Str(s) => Some(s.clone()),
                Vdf::Obj(_) => v.get("path").and_then(|x| x.as_str()).map(|s| s.to_string()),
            };
            if let Some(p) = p {
                let pb = PathBuf::from(p);
                if !pb.as_os_str().is_empty() && !out.iter().any(|x| x == &pb) {
                    out.push(pb);
                }
            }
        }
    }
    out
}

pub fn game_dir_from_steam(steam_dir: &Path) -> Option<PathBuf> {
    for lib in steam_libraries(steam_dir) {
        let manifest = lib
            .join("steamapps")
            .join(format!("appmanifest_{APP_ID}.acf"));
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        let root = parse_vdf(&text);
        let Some(installdir) = root.get("installdir").and_then(|v| v.as_str()) else {
            continue;
        };
        let dir = lib.join("steamapps").join("common").join(installdir);
        if dir.join("GTA5_Enhanced.exe").is_file() {
            return Some(dir);
        }
    }
    None
}