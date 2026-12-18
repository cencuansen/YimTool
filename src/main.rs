#![windows_subsystem = "windows"]

mod app;
mod defender;
mod game;
mod i18n;
mod state;
mod steam;
mod win;

use std::fs;
use std::path::PathBuf;

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    let assets = game::assets_from_exe(&exe);
    let cfg_path = exe
        .parent()
        .map(|p| p.join("config.ini"))
        .unwrap_or_else(|| PathBuf::from("config.ini"));

    // 读取 config.ini 中保存的语言（缺省/无效时为 en），加载语言映射文件
    let mut initial_lang = String::from("en");
    if let Ok(t) = fs::read_to_string(&cfg_path) {
        for line in t.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "lang" {
                    initial_lang = v.trim().to_string();
                }
            }
        }
    }
    i18n::init(&assets.base, &initial_lang);

    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 {
        match args[1].as_str() {
            // 守护进程：等待游戏退出后删除 WINMM.dll
            "--watch-delete" => {
                if let (Some(dir), Some(res)) = (args.get(2), args.get(3)) {
                    game::watch_delete(&PathBuf::from(dir), &PathBuf::from(res));
                }
                return;
            }
            // 退出清理子进程：静默移除 Steam 启动参数 -nobattleye（需要时关闭并重启 Steam）
            "--silent-steam-cleanup" => {
                let log_dir = args
                    .get(2)
                    .map(PathBuf::from)
                    .unwrap_or_default();
                state::silent_steam_cleanup(&log_dir);
                return;
            }
            // 自检：环境检测 + 启动参数写入逻辑（在文本上模拟）
            "--selftest" => {
                let out = args.get(2).cloned().unwrap_or_else(|| "selftest.txt".into());
                let _ = fs::write(&out, run_selftest());
                return;
            }
            // 直接对当前账号执行一次 -nobattleye 写入（要求 Steam 已退出）
            "--fix-launch" => {
                let out = args.get(2).cloned().unwrap_or_else(|| "fix_launch.txt".into());
                let _ = fs::write(&out, run_fix_launch());
                return;
            }
            // 无界面执行启动流程（测试/命令行用）：--auto <结果文件> [inject]
            // 不带 inject：只执行 部署→检查参数→启动→等待窗口；带 inject：窗口出现后再自动执行一次注入
            "--auto" => {
                let out = args.get(2).cloned().unwrap_or_else(|| "auto.txt".into());
                let do_inject = args.get(3).map(|s| s == "inject").unwrap_or(false);
                let report = run_auto(do_inject);
                let _ = fs::write(&out, report);
                return;
            }
            _ => {}
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([840.0, 850.0])
            .with_min_inner_size([720.0, 660.0])
            .with_title(i18n::t("window.title")),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "YimTool",
        options,
        Box::new(move |cc| Ok(Box::new(app::YimApp::new(cc, exe.clone(), assets.clone(), cfg_path.clone())))),
    );
}

fn run_selftest() -> String {
    let mut r = String::new();
    let exe = std::env::current_exe().unwrap_or_default();
    let assets = game::assets_from_exe(&exe);

    r.push_str("===== YimTool Selftest =====\n");

    // 1. 资源
    r.push_str("\n[1] 资源目录 resources/fsl | resources/injector | resources/menu\n");
    r.push_str(&format!(
        "  fsl      : {} ({:?} bytes)\n",
        assets.winmm.display(),
        fs::metadata(&assets.winmm).ok().map(|m| m.len())
    ));
    r.push_str(&format!(
        "  injector : {} ({:?} bytes)\n",
        assets.xenos.display(),
        fs::metadata(&assets.xenos).ok().map(|m| m.len())
    ));
    r.push_str(&format!(
        "  menu     : {} ({:?} bytes)\n",
        assets.menu_dll.display(),
        fs::metadata(&assets.menu_dll).ok().map(|m| m.len())
    ));

    // 2. Steam / 游戏目录
    let st = steam::detect();
    r.push_str("\n[2] Steam 检测\n");
    r.push_str(&format!("  steam_dir : {:?}\n", st.dir));
    r.push_str(&format!("  running   : {}\n", st.running));
    if let Some(a) = &st.account {
        r.push_str(&format!(
            "  account   : {} (persona={}, steamid64={}, account_id={})\n",
            a.account_name, a.persona, a.steamid64, a.account_id
        ));
        r.push_str(&format!("  localconf : {}\n", a.localconfig.display()));
    }
    r.push_str(&format!(
        "  launch_value : {:?}\n  nobattleye_ok: {}\n  error: {:?}\n",
        st.launch_value, st.nobattleye_ok, st.error
    ));

    let (gdir, gsrc) = game::detect_game_dir(None, st.dir.as_deref());
    r.push_str("\n[3] 游戏目录自动检测\n");
    r.push_str(&format!(
        "  dir    : {:?}\n  source : {}\n  exe    : {}\n",
        gdir,
        gsrc,
        gdir.as_ref()
            .map(|d| d.join(game::GAME_PROC).is_file())
            .unwrap_or(false)
    ));

    // 4. ensure_launch_option 逻辑测试
    r.push_str("\n[4] localconfig.vdf LaunchOptions 写入逻辑（文本模拟）\n");
    let base = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"3240220\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"123\"\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-high\"\n\t\t\t\t\t}\n\t\t\t\t\t\"730\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    let check = |label: &str, text: &str, expect_changed: bool, expect_val: Option<&str>, r: &mut String| {
        match steam::ensure_launch_option(text, steam::APP_ID) {
            Ok((new_text, changed, val)) => {
                let lines: Vec<String> = new_text
                    .split('\n')
                    .map(|l| l.trim_end_matches('\r').to_string())
                    .collect();
                let parsed = steam::find_launch_options(&lines, steam::APP_ID);
                let pass = changed == expect_changed
                    && parsed.as_deref() == Some(val.as_str())
                    && expect_val.map(|e| e == val.as_str()).unwrap_or(true);
                r.push_str(&format!(
                    "  [{}] {} changed={} val={:?} reparsed={:?}\n",
                    if pass { "PASS" } else { "FAIL" },
                    label,
                    changed,
                    val,
                    parsed
                ));
            }
            Err(e) => r.push_str(&format!("  [FAIL] {label}: {e}\n")),
        }
    };

    // a. 已有 LaunchOptions "-high" → 追加
    check("append_to_existing", base, true, Some("-high -nobattleye"), &mut r);
    // b. 已包含 -nobattleye → 不修改
    let already = base.replace("\"-high\"", "\"-high -nobattleye\"");
    check("already_present", &already, false, Some("-high -nobattleye"), &mut r);
    // c. 无 LaunchOptions 行 → 插入
    let no_opt = base.replace("\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-high\"\n", "");
    check("insert_into_app_block", &no_opt, true, Some("-nobattleye"), &mut r);
    // d. 无 3240220 应用块 → 新建
    let no_app = base.replace(
        "\t\t\t\t\t\"3240220\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"123\"\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"-high\"\n\t\t\t\t\t}\n",
        "",
    );
    check("create_app_block", &no_app, true, Some("-nobattleye"), &mut r);
    // e. CRLF 文本
    let crlf = base.replace('\n', "\r\n");
    check("crlf_text", &crlf, true, Some("-high -nobattleye"), &mut r);

    // f. 真实 localconfig 文本上模拟：去掉 LaunchOptions 行后再写回
    if let Some(a) = &st.account {
        if let Ok(real) = fs::read_to_string(&a.localconfig) {
            let stripped: String = real
                .split_inclusive('\n')
                .filter(|l| !l.contains("\"LaunchOptions\""))
                .collect();
            match steam::ensure_launch_option(&stripped, steam::APP_ID) {
                Ok((new_text, changed, val)) => {
                    let lines: Vec<String> = new_text
                        .split('\n')
                        .map(|l| l.trim_end_matches('\r').to_string())
                        .collect();
                    let parsed = steam::find_launch_options(&lines, steam::APP_ID);
                    let pass = changed && parsed.as_deref() == Some(val.as_str()) && val.contains("-nobattleye");
                    r.push_str(&format!(
                        "  [{}] real_localconfig_strip_then_write changed={} val={:?} reparsed={:?}\n",
                        if pass { "PASS" } else { "FAIL" },
                        changed,
                        val,
                        parsed
                    ));
                    // 检查其他行未被破坏
                    let orig_lines = stripped.lines().count();
                    let new_lines = new_text.lines().count();
                    r.push_str(&format!(
                        "  line count: before={} after={} (inserted {})\n",
                        orig_lines,
                        new_lines,
                        new_lines as i64 - orig_lines as i64
                    ));
                    // 写一份模拟结果到 exe 目录便于人工核对
                    let sim = exe.with_file_name("selftest_simulated_localconfig.vdf");
                    let _ = fs::write(sim, &new_text);
                }
                Err(e) => r.push_str(&format!("  [FAIL] real_localconfig: {e}\n")),
            }
        }
    }

    r.push_str("\n===== done =====\n");
    r
}

fn run_auto(do_inject: bool) -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    let assets = game::assets_from_exe(&exe);
    let sh = std::sync::Arc::new(std::sync::Mutex::new(state::new_shared()));

    // 与界面 refresh_detection 相同的预检测
    let st = steam::detect();
    let (gdir, gsrc) = game::detect_game_dir(None, st.dir.as_deref());
    {
        let mut g = sh.lock().unwrap();
        g.steam = st;
        g.game_dir = gdir;
        g.game_source = gsrc;
        g.log_dir = assets.base.join("logs");
        g.res = state::ResStatus {
            winmm: fs::metadata(&assets.winmm).ok().map(|m| m.len()),
            xenos: fs::metadata(&assets.xenos).ok().map(|m| m.len()),
            menu: fs::metadata(&assets.menu_dll)
                .ok()
                .map(|m| (assets.menu_name.clone(), m.len())),
        };
    }

    state::run_launch_flow(sh.clone(), assets.clone());
    if do_inject {
        let done = sh.lock().unwrap().phase == state::Phase::Done;
        if done {
            state::run_inject(sh.clone(), assets.clone());
        }
    }
    let snap = { sh.lock().unwrap().clone() };
    let mut r = String::new();
    r.push_str(&format!("phase: {:?}\n", snap.phase));
    for (i, s) in snap.steps.iter().enumerate() {
        r.push_str(&format!(
            "step{}: {:?} | {} | {}\n",
            i + 1,
            s.status,
            s.title(),
            s.detail
        ));
    }
    r.push_str("--- logs ---\n");
    for l in &snap.logs {
        r.push_str(&l.render());
        r.push('\n');
    }
    r.push_str("--- exit cleanup skipped (manual Cleanup & Restore only) ---\n");
    if let Some(dir) = &snap.game_dir {
        r.push_str(&format!(
            "after cleanup: game WINMM.dll exists = {}, backup exists = {}\n",
            dir.join("WINMM.dll").exists(),
            dir.join("WINMM.dll.yimtool.bak").exists()
        ));
    }
    r
}

fn run_fix_launch() -> String {
    let mut r = String::new();
    let st = steam::detect();
    r.push_str(&format!("before: {:?} ok={}\n", st.launch_value, st.nobattleye_ok));
    match (&st.account, st.nobattleye_ok) {
        (None, _) => r.push_str("error: no steam account detected\n"),
        (Some(_), true) => r.push_str(&format!("already configured: {:?}\n", st.launch_value)),
        (Some(a), false) => match steam::write_launch_option(&a.localconfig) {
            Ok((changed, value)) => {
                r.push_str(&format!("write ok: changed={changed} value={value:?}\n"));
                let after = steam::detect();
                r.push_str(&format!(
                    "after : {:?} ok={}\n",
                    after.launch_value, after.nobattleye_ok
                ));
            }
            Err(e) => r.push_str(&format!("write error: {e}\n")),
        },
    }
    r
}