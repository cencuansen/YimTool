//! 多语言支持：语言映射文件位于 <exe目录>\lang\<code>.txt（key=value 格式），
//! 同时内嵌 en / zh-CN 作为兜底（外置文件缺失或被删时仍可用）。默认英文。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub struct LangInfo {
    pub code: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    embedded: &'static str,
}

pub const EN_FILE: &str = include_str!("../lang/en.txt");
pub const ZH_FILE: &str = include_str!("../lang/zh-CN.txt");

pub const LANGS: &[LangInfo] = &[
    LangInfo {
        code: "en",
        name: "English",
        file: "en.txt",
        embedded: EN_FILE,
    },
    LangInfo {
        code: "zh-CN",
        name: "简体中文",
        file: "zh-CN.txt",
        embedded: ZH_FILE,
    },
];

struct LangState {
    base: PathBuf,
    code: String,
    map: HashMap<String, String>,
    en: HashMap<String, String>,
}

/// 已生成过的翻译文本 → (key, 参数)，用于切换语言时把界面上已显示的文案（步骤、日志、提示）
/// 重新按新语言生成，而不必到处保存 key。
type RegMap = HashMap<String, (String, Vec<(String, String)>)>;

static STATE: OnceLock<Mutex<LangState>> = OnceLock::new();
static REG: OnceLock<Mutex<RegMap>> = OnceLock::new();

fn reg_map() -> &'static Mutex<RegMap> {
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register(out: &str, key: &str, args: &[(String, String)]) {
    if out.is_empty() {
        return;
    }
    if let Ok(mut m) = reg_map().lock() {
        if m.len() > 4000 {
            m.clear();
        }
        m.insert(out.to_string(), (key.to_string(), args.to_vec()));
    }
}

fn parse_map(s: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in s.lines() {
        let t = line.trim_start_matches('\u{feff}').trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    m
}

fn load_map(base: &Path, code: &str) -> HashMap<String, String> {
    for info in LANGS {
        if info.code.eq_ignore_ascii_case(code) {
            if let Ok(s) = std::fs::read_to_string(base.join("lang").join(info.file)) {
                let m = parse_map(&s);
                if !m.is_empty() {
                    return m;
                }
            }
            return parse_map(info.embedded);
        }
    }
    HashMap::new()
}

/// 规范化语言代码：不支持的一律回落到 "en"
pub fn normalize_code(code: &str) -> String {
    let c = code.trim();
    for info in LANGS {
        if info.code.eq_ignore_ascii_case(c) {
            return info.code.to_string();
        }
    }
    // 常见简写兼容
    if c.eq_ignore_ascii_case("zh") || c.eq_ignore_ascii_case("zh-cn") || c.eq_ignore_ascii_case("zh_cn") {
        return "zh-CN".to_string();
    }
    "en".to_string()
}

/// 初始化（默认英文）；code 不受支持时回落到 en
pub fn init(base: &Path, code: &str) {
    let code = normalize_code(code);
    let st = LangState {
        base: base.to_path_buf(),
        en: load_map(base, "en"),
        map: load_map(base, &code),
        code,
    };
    match STATE.get() {
        Some(m) => {
            if let Ok(mut g) = m.lock() {
                *g = st;
            }
        }
        None => {
            let _ = STATE.set(Mutex::new(st));
        }
    }
}

/// 切换语言（重新读取映射文件），返回新的语言代码
pub fn set_lang(code: &str) -> String {
    let code = normalize_code(code);
    if let Some(m) = STATE.get() {
        if let Ok(mut g) = m.lock() {
            let base = g.base.clone();
            g.en = load_map(&base, "en");
            g.map = load_map(&base, &code);
            g.code = code.clone();
        }
    }
    code
}

pub fn current_code() -> String {
    STATE
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.code.clone()))
        .unwrap_or_else(|| "en".to_string())
}

/// 取翻译文本（找不到 key 时退回 en，再退回 key 本身）
pub fn t(key: &str) -> String {
    let out = lookup(key);
    register(&out, key, &[]);
    out
}

fn lookup(key: &str) -> String {
    if let Some(m) = STATE.get() {
        if let Ok(g) = m.lock() {
            if let Some(v) = g.map.get(key) {
                return v.clone();
            }
            if let Some(v) = g.en.get(key) {
                return v.clone();
            }
        }
    }
    key.to_string()
}

fn apply_args(mut s: String, args: &[(String, String)]) -> String {
    for (k, v) in args {
        let pat = format!("{{{k}}}");
        if s.contains(&pat) {
            s = s.replace(&pat, v);
        }
    }
    s
}

/// 取翻译文本并替换占位符：映射值里的 `{name}` 会替换为 args 中 name 对应的值
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    let owned: Vec<(String, String)> = args
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    tv(key, &owned)
}

/// 与 `tf` 相同，但参数已是拥有所有权的字符串（供日志等需要保存参数的结构复用）
pub fn tv(key: &str, args: &[(String, String)]) -> String {
    let s = apply_args(lookup(key), args);
    register(&s, key, args);
    s
}

/// 把一段已翻译文本重新按当前语言生成（找不到登记记录时原样返回）
pub fn retranslate(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    // 1) 直接命中登记表：用保存的 key + 参数重新生成（参数递归重译）
    let hit = reg_map()
        .lock()
        .ok()
        .and_then(|m| m.get(text).cloned());
    if let Some((key, args)) = hit {
        let args2: Vec<(String, String)> = args
            .iter()
            .map(|(k, v)| (k.clone(), retranslate_arg(v)))
            .collect();
        return apply_args(lookup(&key), &args2);
    }
    // 2) 带 [HH:MM:SS] 时间戳前缀的界面日志行
    if text.starts_with('[') {
        if let Some(pos) = text.find("] ") {
            let (pre, rest) = text.split_at(pos + 2);
            let r = retranslate(rest);
            return format!("{pre}{r}");
        }
    }
    // 3) 常见前后缀包装（如 "✖ {msg}"）
    for pre in ["✖ ", "⚠ ", "⏳ ", "✔ ", "→ ", "– "] {
        if let Some(rest) = text.strip_prefix(pre) {
            let r = retranslate(rest);
            if r != rest {
                return format!("{pre}{r}");
            }
        }
    }
    text.to_string()
}

/// 占位符参数值的重译：可能本身就是另一条翻译文本，也可能是用分隔符拼接的多条
fn retranslate_arg(v: &str) -> String {
    let direct = retranslate(v);
    if direct != v {
        return direct;
    }
    for sep in ["; ", "；"] {
        if v.contains(sep) {
            let parts: Vec<&str> = v.split(sep).collect();
            let joined: Vec<String> = parts.iter().map(|p| retranslate(p.trim())).collect();
            let cur_sep = t("common.sep");
            return joined.join(&cur_sep);
        }
    }
    v.to_string()
}