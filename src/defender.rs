//! Windows Defender 排除项
//!
//! 通过 PowerShell 调用 Defender 的 MpPreference 接口（`Get-MpPreference` / `Add-MpPreference`），
//! 把游戏目录加入「病毒和威胁防护 → 排除项」，避免部署 WINMM.dll 时被实时防护拦截或隔离。
//!
//! 说明：这些命令要求管理员权限（本程序已提权）；若系统被第三方杀软接管或由组策略强制配置，
//! 调用会失败，此时把 PowerShell 返回的错误原文交给界面显示，由用户自行在 Windows 安全中心添加。

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 执行一段 PowerShell（无窗口），返回 stdout；失败时返回错误说明
fn ps(script: &str) -> Result<String, String> {
    let full = format!(
        "$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[System.Text.Encoding]::UTF8; {}",
        script
    );
    let out = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &full,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("powershell: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(if msg.is_empty() {
            format!("powershell exit {}", out.status)
        } else {
            msg
        });
    }
    Ok(stdout)
}

fn norm(p: &str) -> String {
    p.trim().trim_end_matches('\\').to_lowercase()
}

/// 读取 Defender 当前的「路径排除项」列表
pub fn exclusions() -> Result<Vec<String>, String> {
    let s = ps("$p=(Get-MpPreference -ErrorAction Stop).ExclusionPath; if($p){$p}")?;
    let mut out: Vec<String> = Vec::new();
    for l in s.lines() {
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        // 未提权 / Defender 被接管时，Get-MpPreference 会把 "N/A: ..." 当普通输出打印且退出码仍为 0
        if l.starts_with("N/A") || l.contains("Must be an administrator") {
            return Err(l.to_string());
        }
        out.push(l.to_string());
    }
    Ok(out)
}

/// 判断某个目录（或它的某个父目录）是否已在排除项中
pub fn is_excluded(dir: &Path) -> Result<bool, String> {
    let target = norm(&dir.display().to_string());
    for e in exclusions()? {
        let e = norm(&e);
        if e.is_empty() {
            continue;
        }
        if target == e || target.starts_with(&format!("{e}\\")) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 把目录加入 Defender 路径排除项，并回读校验
pub fn add_exclusion(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{}", dir.display()));
    }
    let q = dir.display().to_string().replace('\'', "''");
    ps(&format!(
        "try {{ Add-MpPreference -ExclusionPath '{q}' -ErrorAction Stop }} catch {{ throw $_.Exception.Message }}"
    ))?;
    if is_excluded(dir)? {
        Ok(())
    } else {
        Err(String::from("exclusion not visible after add"))
    }
}
