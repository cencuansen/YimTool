//! egui 界面

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};

use crate::game::{self, Assets};
use crate::i18n::{self, t, tf, LANGS};
use crate::state::{self, Phase, Shared, StepStatus, ToastKind};
use crate::steam;

const C_BG: Color32 = Color32::from_rgb(17, 19, 25);
const C_CARD: Color32 = Color32::from_rgb(27, 30, 39);
const C_BORDER: Color32 = Color32::from_rgb(46, 52, 67);
const C_TEXT: Color32 = Color32::from_rgb(230, 233, 240);
const C_DIM: Color32 = Color32::from_rgb(138, 146, 166);
const C_ACCENT: Color32 = Color32::from_rgb(66, 133, 244);
const C_OK: Color32 = Color32::from_rgb(60, 200, 115);
const C_WARN: Color32 = Color32::from_rgb(245, 168, 40);
const C_ERR: Color32 = Color32::from_rgb(240, 90, 86);
const C_RUN: Color32 = Color32::from_rgb(120, 172, 255);

#[derive(Clone)]
struct Config {
    game_dir: String,
    /// 界面语言代码（en / zh-CN），默认 en
    lang: String,
    /// 用户自定义资源文件路径（空 = 使用 resources 下默认文件）
    fsl: String,
    xenos: String,
    menu: String,
}

fn load_config(path: &Path) -> Config {
    let mut c = Config {
        game_dir: String::new(),
        lang: String::from("en"),
        fsl: String::new(),
        xenos: String::new(),
        menu: String::new(),
    };
    if let Ok(t) = fs::read_to_string(path) {
        for line in t.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "game_dir" => c.game_dir = v.to_string(),
                    "lang" if !v.is_empty() => c.lang = i18n::normalize_code(v),
                    "fsl" => c.fsl = v.to_string(),
                    "xenos" => c.xenos = v.to_string(),
                    "menu" => c.menu = v.to_string(),
                    _ => {}
                }
            }
        }
    }
    c
}

fn save_config(path: &Path, c: &Config) {
    let clean = |s: &str| s.replace(['\r', '\n'], "");
    let _ = fs::write(
        path,
        format!(
            "game_dir={}\nlang={}\nfsl={}\nxenos={}\nmenu={}\n",
            clean(&c.game_dir),
            i18n::normalize_code(&c.lang),
            clean(&c.fsl),
            clean(&c.xenos),
            clean(&c.menu),
        ),
    );
}

pub struct YimApp {
    shared: Arc<Mutex<Shared>>,
    assets: Assets,
    exe_path: PathBuf,
    cfg_path: PathBuf,
    cfg: Config,
    centered: bool,
    last_refresh: Instant,
    confirm_steam: bool,
    confirm_cleanup: bool,
    confirm_defender: bool,
    /// 已检查过 Defender 排除项的游戏目录（避免每次刷新都启动 PowerShell）
    defender_checked: Option<PathBuf>,
}

impl YimApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        exe_path: PathBuf,
        assets: Assets,
        cfg_path: PathBuf,
    ) -> Self {
        setup_style(&cc.egui_ctx);
        let cfg = load_config(&cfg_path);
        i18n::init(&assets.base, &cfg.lang);
        let shared = Arc::new(Mutex::new(state::new_shared()));
        {
            let mut g = shared.lock().unwrap();
            g.log_dir = assets.base.join("logs");
        }
        let mut app = YimApp {
            shared,
            assets,
            exe_path,
            cfg_path,
            cfg,
            centered: false,
            last_refresh: Instant::now() - Duration::from_secs(10),
            confirm_steam: false,
            confirm_cleanup: false,
            confirm_defender: false,
            defender_checked: None,
        };
        app.apply_asset_overrides();
        state::logk(&app.shared, "app.startup_log");
        app.refresh_detection();
        app
    }

    fn save_cfg(&self) {
        save_config(&self.cfg_path, &self.cfg);
    }

    /// 按 config.ini 中的自定义路径覆盖 3 个资源文件路径（空则保持 resources 默认）
    fn apply_asset_overrides(&mut self) {
        let base = game::assets_from_exe(&self.exe_path);
        let mut a = base;
        if !self.cfg.fsl.trim().is_empty() {
            a.winmm = PathBuf::from(self.cfg.fsl.trim());
        }
        if !self.cfg.xenos.trim().is_empty() {
            a.xenos = PathBuf::from(self.cfg.xenos.trim());
        }
        if !self.cfg.menu.trim().is_empty() {
            let p = PathBuf::from(self.cfg.menu.trim());
            a.menu_name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "YimMenuV2-CN.dll".into());
            a.menu_dll = p;
        }
        self.assets = a;
    }

    fn refresh_detection(&mut self) {
        let st = steam::detect();
        let prev_pid = self
            .shared
            .lock()
            .ok()
            .and_then(|g| g.game_pid);
        let over = if self.cfg.game_dir.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.cfg.game_dir.trim()))
        };
        let (gdir, gsrc) = game::detect_game_dir(over.as_deref(), st.dir.as_deref());
        let pid = crate::win::find_process(game::GAME_PROC);
        let be = crate::win::find_process(game::BE_PROC).is_some();
        let res = state::ResStatus {
            winmm: fs::metadata(&self.assets.winmm).ok().map(|m| m.len()),
            xenos: fs::metadata(&self.assets.xenos).ok().map(|m| m.len()),
            menu: if self.assets.menu_dll.is_file() {
                fs::metadata(&self.assets.menu_dll)
                    .ok()
                    .map(|m| (self.assets.menu_name.clone(), m.len()))
            } else {
                None
            },
        };
        let winmm_present = gdir
            .as_ref()
            .map(|d| {
                d.join("WINMM.dll").exists() || d.join("WINMM.dll.yimtool.bak").exists()
            })
            .unwrap_or(false);
        let menu_console = match pid {
            // 以 YimMenuV2 注入后创建的控制台窗口（标题 YimMenuV2）作为注入完成的唯一判断依据
            Some(p) => crate::win::has_yimmenu_console(p),
            None => false,
        };
        if let Ok(mut g) = self.shared.lock() {
            g.steam = st;
            g.game_dir = gdir;
            g.game_source = gsrc;
            g.game_pid = pid;
            g.be_running = be;
            g.game_window = pid
                .map(|p| crate::win::has_visible_window(p))
                .unwrap_or(false);
            g.res = res;
            g.winmm_present = winmm_present;
            g.menu_console = menu_console;
            // 追踪「通过本程序启动的游戏」是否已退出
            if g.launched_by_tool {
                if pid.is_some() {
                    g.game_exited = false;
                } else if prev_pid.is_some() {
                    g.game_exited = true;
                }
            }
            // 游戏已退出：步骤列表回到初始待执行状态（不保留上一次的完成/失败进度）
            if pid.is_none() && prev_pid.is_some() {
                if g.phase != state::Phase::Running && !g.injecting && !g.cleaning {
                    g.steps = state::default_steps();
                    g.phase = state::Phase::Idle;
                }
            }
        }
        // 游戏目录变化时重新检查 Defender 排除项（PowerShell 调用较重，只在目录变化时做一次）
        let need_def_check = {
            let g = self.shared.lock().unwrap();
            let same = match (&self.defender_checked, &g.game_dir) {
                (Some(c), Some(d)) => c == d,
                (None, None) => true,
                _ => false,
            };
            !same && !g.defender_busy
        };
        if need_def_check {
            let dir = {
                let g = self.shared.lock().unwrap();
                g.game_dir.clone()
            };
            match dir {
                Some(d) => {
                    self.defender_checked = Some(d);
                    self.start_defender_check();
                }
                None => self.defender_checked = None,
            }
        }
        // 通过本程序启动的游戏已退出：仅更新状态（不再自动执行静默清理，清理/恢复需用户点击「清理并恢复」）
    }

    /// 后台检查游戏目录是否已在 Defender 排除项中
    fn start_defender_check(&self) {
        let sh = self.shared.clone();
        if let Ok(mut g) = sh.lock() {
            if g.defender_busy {
                return;
            }
            g.defender_busy = true;
        }
        std::thread::spawn(move || {
            let dir = match sh.lock() {
                Ok(g) => g.game_dir.clone(),
                Err(_) => None,
            };
            let Some(dir) = dir else {
                if let Ok(mut g) = sh.lock() {
                    g.defender_busy = false;
                }
                return;
            };
            let res = crate::defender::is_excluded(&dir);
            if let Ok(mut g) = sh.lock() {
                g.defender_busy = false;
                match res {
                    Ok(v) => {
                        g.defender_excluded = Some(v);
                        g.defender_note.clear();
                    }
                    Err(e) => {
                        g.defender_excluded = None;
                        g.defender_note = e;
                    }
                }
            }
        });
    }

    /// 把游戏目录加入 Defender 排除项（用户确认后调用）
    fn start_defender_add(&self) {
        let sh = self.shared.clone();
        if let Ok(mut g) = sh.lock() {
            if g.defender_busy {
                return;
            }
            g.defender_busy = true;
        }
        std::thread::spawn(move || {
            let dir = match sh.lock() {
                Ok(g) => g.game_dir.clone(),
                Err(_) => None,
            };
            let Some(dir) = dir else {
                if let Ok(mut g) = sh.lock() {
                    g.defender_busy = false;
                }
                return;
            };
            let p = dir.display().to_string();
            let (msg, kind, mark) = match crate::defender::add_exclusion(&dir) {
                Ok(()) => (tf("defender.added", &[("p", &p)]), ToastKind::Ok, "✔"),
                Err(e) => (tf("defender.failed", &[("e", &e)]), ToastKind::Err, "✖"),
            };
            state::log(&sh, format!("{mark} {msg}"));
            if let Ok(mut g) = sh.lock() {
                g.defender_busy = false;
            }
            state::set_toast(&sh, kind, msg);
            // 写入后回读，更新按钮状态
            let after = crate::defender::is_excluded(&dir);
            if let Ok(mut g) = sh.lock() {
                match after {
                    Ok(v) => {
                        g.defender_excluded = Some(v);
                        g.defender_note.clear();
                    }
                    Err(e) => {
                        g.defender_excluded = None;
                        g.defender_note = e;
                    }
                }
            }
        });
    }

    fn start_launch_flow(&mut self) {
        let sh = self.shared.clone();
        let assets = self.assets.clone();
        std::thread::spawn(move || state::run_launch_flow(sh, assets));
    }

    fn start_configure_steam(&mut self) {
        let sh = self.shared.clone();
        std::thread::spawn(move || state::run_configure_steam(sh));
    }

    fn start_inject(&mut self) {
        let sh = self.shared.clone();
        let assets = self.assets.clone();
        std::thread::spawn(move || state::run_inject(sh, assets));
    }

    fn start_cleanup_restore(&mut self) {
        let sh = self.shared.clone();
        let assets = self.assets.clone();
        let exe = self.exe_path.clone();
        std::thread::spawn(move || state::run_cleanup_restore(sh, assets, exe));
    }

    fn pick_game_dir(&mut self) {
        if let Some(dir) = rfd::FileDialog::new()
            .set_title(t("app.folder_dialog"))
            .pick_folder()
        {
            if dir.join(game::GAME_PROC).is_file() {
                let dir = crate::win::upper_drive(dir);
                self.cfg.game_dir = dir.to_string_lossy().to_string();
                self.save_cfg();
                self.refresh_detection();
                let m = tf("app.game_dir_set", &[("dir", &dir.display().to_string())]);
                state::log(&self.shared, &m);
                state::set_toast(&self.shared, ToastKind::Ok, m);
            } else {
                let m = t("app.game_dir_invalid");
                state::log(&self.shared, format!("✖ {m}"));
                state::set_toast(&self.shared, ToastKind::Err, m);
            }
        }
    }

    /// 用户自定义选择资源文件：kind = "fsl" | "xenos" | "menu"
    fn pick_resource(&mut self, kind: &str) {
        let (title_key, filter_name, filter_ext, invalid_key) = match kind {
            "fsl" => ("card1.pick_fsl_title", "WINMM.dll", "dll", "app.res_invalid_fsl"),
            "xenos" => ("card1.pick_xenos_title", "Xenos64.exe", "exe", "app.res_invalid_xenos"),
            _ => ("card1.pick_menu_title", "YimMenuV2-CN.dll", "dll", "app.res_invalid_menu"),
        };
        // 默认打开当前输入框所显示文件所在的目录
        let cur_file: &Path = match kind {
            "fsl" => &self.assets.winmm,
            "xenos" => &self.assets.xenos,
            _ => &self.assets.menu_dll,
        };
        let start_dir = cur_file
            .parent()
            .map(|p| p.to_path_buf())
            .filter(|p| p.is_dir())
            .or_else(|| {
                let d = match kind {
                    "fsl" => self.assets.base.join("resources").join("fsl"),
                    "xenos" => self.assets.base.join("resources").join("injector"),
                    _ => self.assets.base.join("resources").join("menu"),
                };
                if d.is_dir() { Some(d) } else { None }
            });
        let mut dlg = rfd::FileDialog::new()
            .set_title(t(title_key))
            .add_filter(filter_ext, &[filter_ext]);
        if let Some(d) = start_dir {
            if d.is_dir() {
                dlg = dlg.set_directory(d);
            }
        }
        let Some(file) = dlg.pick_file() else {
            return;
        };
        let file = crate::win::upper_drive(file);
        let ok = file.is_file()
            && file
                .extension()
                .map(|e| e.to_string_lossy().eq_ignore_ascii_case(filter_ext))
                .unwrap_or(false)
            && (kind != "fsl"
                || file
                    .file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case(filter_name))
                    .unwrap_or(false));
        if !ok {
            let m = t(invalid_key);
            state::log(&self.shared, format!("✖ {m}"));
            state::set_toast(&self.shared, ToastKind::Err, m);
            return;
        }
        let path_s = file.to_string_lossy().to_string();
        let label_key = match kind {
            "fsl" => "res.fsl",
            "xenos" => "res.injector",
            _ => "res.menu",
        };
        match kind {
            "fsl" => self.cfg.fsl = path_s.clone(),
            "xenos" => self.cfg.xenos = path_s.clone(),
            _ => self.cfg.menu = path_s.clone(),
        }
        self.save_cfg();
        self.apply_asset_overrides();
        self.refresh_detection();
        let m = tf(
            "app.res_set",
            &[("label", &t(label_key)), ("path", &path_s)],
        );
        state::log(&self.shared, &m);
        state::set_toast(&self.shared, ToastKind::Ok, m);
    }

    /// 切换界面语言：重新加载映射文件、保存到 config.ini、刷新窗口标题与界面
    fn switch_lang(&mut self, ctx: &egui::Context, code: &str) {
        let code = i18n::set_lang(code);
        if self.cfg.lang != code {
            self.cfg.lang = code.clone();
            self.save_cfg();
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(t("window.title")));
        if let Ok(mut g) = self.shared.lock() {
            // 步骤名与日志都保存了 i18n key，渲染时按当前语言生成；这里只处理
            // 仍在缓存里的「纯文本」内容（步骤详情、toast）
            for s in g.steps.iter_mut() {
                s.detail = i18n::retranslate(&s.detail);
            }
            if let Some(t) = &mut g.toast {
                t.text = i18n::retranslate(&t.text);
            }
        }
    }
}

impl eframe::App for YimApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 首次显示时把窗口定位到所在屏幕工作区的水平+垂直正中
        if !self.centered {
            self.centered = crate::win::center_own_window();
        }

        // 关闭 YimTool 时不再执行任何静默清理：WINMM.dll 与 Steam 启动参数的清理/恢复仅由用户点击「清理并恢复」按钮触发
        if self.last_refresh.elapsed() >= Duration::from_millis(1000) {
            self.refresh_detection();
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(150));

        let snap = { self.shared.lock().unwrap().clone() };

        egui::CentralPanel::default()
            .frame(egui::Frame {
                fill: C_BG,
                inner_margin: egui::Margin::same(14),
                ..Default::default()
            })
            .show(ctx, |ui| {
                // ---------------- 顶栏 ----------------
                ui.horizontal(|ui| {
                    ui.label(RichText::new("YimTool").size(22.0).color(C_TEXT).strong());
                    ui.label(
                        RichText::new(t("app.subtitle"))
                            .size(13.0)
                            .color(C_DIM),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(t("app.version")).size(12.0).color(C_DIM));
                        let cur = i18n::current_code();
                        let cur_name = LANGS
                            .iter()
                            .find(|l| l.code == cur)
                            .map(|l| l.name)
                            .unwrap_or("English");
                        let mut picked: Option<String> = None;
                        egui::ComboBox::from_id_salt("lang_selector")
                            .selected_text(RichText::new(format!("🌐 {cur_name}")).size(12.5))
                            .width(104.0)
                            .show_ui(ui, |ui| {
                                for l in LANGS {
                                    if hand(ui.selectable_label(l.code == cur, l.name)).clicked()
                                    {
                                        picked = Some(l.code.to_string());
                                    }
                                }
                            });
                        if let Some(code) = picked {
                            if code != cur {
                                self.switch_lang(ctx, &code);
                            }
                        }
                    });
                });

                // toast 提示改为浮层（见下方 egui::Area），不占用文档流，避免界面抖动
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;

                        // ---------------- ① 环境检测 ----------------
                        card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(t("card1.title")).size(14.5).color(C_TEXT).strong());
                            ui.add_space(6.0);
                            ui.spacing_mut().item_spacing.y = 6.0;
                            // 游戏运行中（已启动）时禁用所有「选择…」按钮，避免运行期间更换目录/资源
                            let selects_enabled = snap.game_pid.is_none();

                            // 游戏目录：不可编辑输入框（显示路径） + 选择按钮（行内对齐）
                            let game_path_txt = match &snap.game_dir {
                                Some(d) => d.display().to_string(),
                                None => t("card1.game_dir_missing"),
                            };
                            if path_picker_row(
                                ui,
                                &t("card1.game_dir"),
                                &game_path_txt,
                                snap.game_dir.is_some(),
                                &t("card1.select"),
                                &t("card1.game_dir_missing"),
                                selects_enabled,
                                &t("card1.locked_tip"),
                            ) {
                                self.pick_game_dir();
                            }
                            if !self.cfg.game_dir.is_empty() {
                                ui.horizontal(|ui| {
                                    let r = ui.add_enabled(
                                        selects_enabled,
                                        egui::Button::new(RichText::new(t("card1.auto")).size(12.0)),
                                    );
                                    let r = if selects_enabled {
                                        r
                                    } else {
                                        r.on_disabled_hover_text(t("card1.locked_tip"))
                                    };
                                    if hand(r).clicked() {
                                        self.cfg.game_dir.clear();
                                        self.save_cfg();
                                        self.refresh_detection();
                                    }
                                });
                            }

                            // Defender 排除项：把游戏目录加入「病毒和威胁防护 → 排除项」，避免部署 WINMM.dll 被拦截
                            if snap.game_dir.is_some() {
                                // 行内所有控件统一高度，避免文字与按钮垂直方向不齐
                                const DEF_ROW_H: f32 = 26.0;
                                let text_w = |ui: &egui::Ui, s: &str, size: f32| -> f32 {
                                    ui.fonts(|f| {
                                        f.layout_no_wrap(
                                            s.to_owned(),
                                            egui::FontId::proportional(size),
                                            C_TEXT,
                                        )
                                        .size()
                                        .x
                                    }) + 4.0
                                };
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [80.0, DEF_ROW_H],
                                        egui::Label::new(
                                            RichText::new(t("card1.defender")).color(C_DIM).size(13.0),
                                        ),
                                    );
                                    let already = snap.defender_excluded == Some(true) && !snap.defender_busy;
                                    if already {
                                        let s = t("card1.defender_added");
                                        let w = text_w(ui, &s, 13.0);
                                        ui.add_sized(
                                            [w, DEF_ROW_H],
                                            egui::Label::new(RichText::new(s).color(C_OK).size(13.0)),
                                        );
                                    } else {
                                        // 「将游戏目录 [添加] 到白名单」
                                        let pre = t("card1.defender_pre");
                                        let w = text_w(ui, &pre, 13.0);
                                        ui.add_sized(
                                            [w, DEF_ROW_H],
                                            egui::Label::new(
                                                RichText::new(pre).color(C_DIM).size(13.0),
                                            ),
                                        );
                                        let add_btn = egui::Button::new(
                                            RichText::new(t("card1.defender_add"))
                                                .size(12.5)
                                                .color(C_WARN),
                                        )
                                        .min_size(egui::vec2(52.0, DEF_ROW_H));
                                        let add_resp = ui.add_enabled(!snap.defender_busy, add_btn);
                                        if snap.defender_busy {
                                            let _ = add_resp
                                                .on_disabled_hover_text(t("card1.defender_checking"));
                                        } else if hand(add_resp).clicked() {
                                            self.confirm_defender = true;
                                        }
                                        let post = t("card1.defender_post");
                                        let w = text_w(ui, &post, 13.0);
                                        ui.add_sized(
                                            [w, DEF_ROW_H],
                                            egui::Label::new(
                                                RichText::new(post).color(C_DIM).size(13.0),
                                            ),
                                        );
                                        if snap.defender_busy {
                                            let s = t("card1.defender_checking");
                                            let w = text_w(ui, &s, 12.5);
                                            ui.add_sized(
                                                [w, DEF_ROW_H],
                                                egui::Label::new(
                                                    RichText::new(s).color(C_RUN).size(12.5),
                                                ),
                                            );
                                        }
                                    }
                                    // 「重新检查」始终可用：既可以在本程序添加后刷新，也可以在
                                    // Windows 安全中心里手动添加后回到这里刷新状态
                                    let recheck = egui::Button::new(
                                        RichText::new(t("card1.defender_recheck")).size(12.5),
                                    )
                                    .min_size(egui::vec2(78.0, DEF_ROW_H));
                                    if hand(ui.add(recheck)).clicked() {
                                        self.start_defender_check();
                                    }
                                });
                                // 读取失败时的原因单独占一行，避免挤在同一行导致错位
                                if !snap.defender_note.is_empty() {
                                    let short: String =
                                        snap.defender_note.chars().take(46).collect();
                                    let tip = t("card1.defender_note_tip");
                                    ui.horizontal(|ui| {
                                        ui.add_space(80.0);
                                        ui.label(
                                            RichText::new(format!("⚠ {short}"))
                                                .color(C_WARN)
                                                .size(11.5),
                                        )
                                        .on_hover_text(format!("{}\n{}", tip, snap.defender_note));
                                    });
                                }
                            }

                            // 资源文件：FSL / 注入器 / 菜单（输入框显示绝对路径）
                            let fsl_txt = self.assets.winmm.display().to_string();
                            if path_picker_row(
                                ui,
                                &t("res.fsl"),
                                &fsl_txt,
                                snap.res.winmm.is_some(),
                                &t("card1.select"),
                                &t("card1.res_missing"),
                                selects_enabled,
                                &t("card1.locked_tip"),
                            ) {
                                self.pick_resource("fsl");
                            }
                            let xenos_txt = self.assets.xenos.display().to_string();
                            if path_picker_row(
                                ui,
                                &t("res.injector"),
                                &xenos_txt,
                                snap.res.xenos.is_some(),
                                &t("card1.select"),
                                &t("card1.res_missing"),
                                selects_enabled,
                                &t("card1.locked_tip"),
                            ) {
                                self.pick_resource("xenos");
                            }
                            let menu_txt = self.assets.menu_dll.display().to_string();
                            if path_picker_row(
                                ui,
                                &t("res.menu"),
                                &menu_txt,
                                snap.res.menu.is_some(),
                                &t("card1.select"),
                                &t("card1.res_missing"),
                                selects_enabled,
                                &t("card1.locked_tip"),
                            ) {
                                self.pick_resource("menu");
                            }

                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [80.0, 20.0],
                                    egui::Label::new(
                                        RichText::new(t("card1.game_proc")).color(C_DIM).size(13.0),
                                    ),
                                );
                                match snap.game_pid {
                                    Some(pid) => {
                                        ui.label(
                                            RichText::new(tf(
                                                "card1.proc_running",
                                                &[("pid", &pid.to_string())],
                                            ))
                                            .color(C_OK)
                                            .size(13.0),
                                        );
                                    }
                                    None => {
                                        ui.label(
                                            RichText::new(t("card1.proc_stopped"))
                                                .color(C_DIM)
                                                .size(13.0),
                                        );
                                    }
                                }
                                if snap.be_running {
                                    ui.label(
                                        RichText::new(t("card1.be_running"))
                                            .color(C_ERR)
                                            .size(13.0),
                                    );
                                }
                            });
                        });

                        // ---------------- ② Steam 启动参数 ----------------
                        card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(t("card2.title"))
                                    .size(14.5)
                                    .color(C_TEXT)
                                    .strong(),
                            );
                            ui.add_space(4.0);
                            let st = &snap.steam;
                            egui::Grid::new("grid_steam")
                                .num_columns(2)
                                .spacing([14.0, 7.0])
                                .show(ui, |ui| {
                                    ui.label(RichText::new(t("card2.account")).color(C_DIM).size(13.0));
                                    match &st.account {
                                        Some(a) => {
                                            ui.label(
                                                RichText::new(format!(
                                                    "{}（{}）",
                                                    a.account_name, a.persona
                                                ))
                                                .color(C_TEXT)
                                                .size(13.0),
                                            );
                                        }
                                        None => {
                                            ui.label(
                                                RichText::new(t("card2.not_detected"))
                                                    .color(C_DIM)
                                                    .size(13.0),
                                            );
                                        }
                                    }
                                    ui.end_row();

                                    ui.label(RichText::new(t("card2.launch_option")).color(C_DIM).size(13.0));
                                    ui.vertical(|ui| {
                                        if let Some(err) = &st.error {
                                            ui.label(
                                                RichText::new(format!("⚠ {err}"))
                                                    .color(C_WARN)
                                                    .size(13.0),
                                            );
                                        } else if st.nobattleye_ok {
                                            let v =
                                                st.launch_value.clone().unwrap_or_default();
                                            ui.label(
                                                RichText::new(tf("card2.ok", &[("v", &v)]))
                                                    .color(C_OK)
                                                    .size(13.0),
                                            );
                                        } else if let Some(v) = &st.launch_value {
                                            ui.label(
                                                RichText::new(tf("card2.missing", &[("v", v)]))
                                                    .color(C_WARN)
                                                    .size(13.0),
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new(t("card2.none"))
                                                    .color(C_WARN)
                                                    .size(13.0),
                                            );
                                        }
                                        ui.horizontal(|ui| {
                                            let has_cfg = st
                                                .account
                                                .as_ref()
                                                .map(|a| a.localconfig.is_file())
                                                .unwrap_or(false);
                                            let can_fix = has_cfg
                                                && !st.nobattleye_ok
                                                && !snap.steam_busy;
                                            let label = if snap.steam_busy {
                                                t("card2.configuring")
                                            } else {
                                                t("card2.auto")
                                            };
                                            if hand(ui.add_enabled(
                                                    can_fix,
                                                    egui::Button::new(label),
                                                ))
                                                .clicked()
                                            {
                                                if st.running {
                                                    self.confirm_steam = true;
                                                } else {
                                                    self.start_configure_steam();
                                                }
                                            }
                                            if st.nobattleye_ok {
                                                ui.label(
                                                    RichText::new(t("card2.no_change"))
                                                        .color(C_DIM)
                                                        .size(12.0),
                                                );
                                            }
                                        });
                                    });
                                    ui.end_row();
                                });
                        });

                        // ---------------- ③ 启动 / 注入 ----------------
                        card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(t("card3.title")).size(14.5).color(C_TEXT).strong());
                            ui.add_space(6.0);

                            let running = snap.phase == Phase::Running;
                            // 不满足条件时禁用「启动」，并给出明确原因
                            let game_running_external =
                                snap.game_pid.is_some() && !snap.launched_by_tool;
                            let injected = snap.menu_console;
                            let block_reason: String = if injected {
                                t("block.injected")
                            } else if game_running_external {
                                t("block.running_external")
                            } else if snap.game_pid.is_some() {
                                t("block.game_running")
                            } else if snap.game_dir.is_none() {
                                t("block.no_game_dir")
                            } else if snap.defender_busy {
                                t("block.defender_checking")
                            } else if snap.defender_excluded != Some(true) {
                                // 强制要求：游戏目录必须先加入安全中心白名单，避免 WINMM.dll 被拦截
                                if snap.defender_note.is_empty() {
                                    t("block.defender")
                                } else {
                                    tf("block.defender_error", &[("e", &snap.defender_note)])
                                }
                            } else if snap.res.winmm.is_none()
                                || snap.res.xenos.is_none()
                                || snap.res.menu.is_none()
                            {
                                t("block.missing_res")
                            } else if !snap.steam.nobattleye_ok {
                                if let Some(err) = &snap.steam.error {
                                    tf("block.steam_error", &[("err", err)])
                                } else {
                                    t("block.steam_opt")
                                }
                            } else {
                                String::new()
                            };
                            // 「注入」的启用条件：检测到游戏可见窗口即可；若已发现 YimMenuV2 控制台窗口（已注入）则禁用
                            let inject_block: String = if snap.menu_console {
                                t("inject_block.injected")
                            } else if snap.game_window {
                                String::new()
                            } else {
                                t("inject_block.no_window")
                            };
                            // 「清理并恢复」：仅在游戏未运行、且存在待清理内容（游戏目录有 WINMM.dll 或已设置 -nobattleye）时可用
                            let cleanup_block: String = if snap.cleaning {
                                t("cleanup_block.cleaning")
                            } else if running || snap.injecting || snap.steam_busy {
                                t("cleanup_block.busy")
                            } else if snap.game_pid.is_some() {
                                if game_running_external {
                                    t("cleanup_block.running_external")
                                } else {
                                    t("cleanup_block.running")
                                }
                            } else if !(snap.winmm_present || snap.steam.nobattleye_ok) {
                                t("cleanup_block.nothing")
                            } else {
                                String::new()
                            };

                            ui.horizontal(|ui| {
                                let can_start = !running
                                    && !snap.steam_busy
                                    && !snap.cleaning
                                    && block_reason.is_empty();
                                let start_btn = egui::Button::new(
                                    RichText::new(t("btn.start"))
                                        .size(15.0)
                                        .color(Color32::WHITE),
                                )
                                .fill(if can_start {
                                    C_ACCENT
                                } else {
                                    Color32::from_rgb(50, 56, 70)
                                })
                                .min_size(egui::vec2(200.0, 38.0));
                                let resp = ui.add_enabled(can_start, start_btn);
                                let resp = if !can_start && !running && !block_reason.is_empty() {
                                    resp.on_disabled_hover_text(tf(
                                        "hover.cannot_start",
                                        &[("reason", &block_reason)],
                                    ))
                                } else {
                                    resp
                                };
                                if hand(resp).clicked() {
                                    self.start_launch_flow();
                                }

                                // 「注入」：由用户自行决定何时注入
                                let can_inject = inject_block.is_empty();
                                let inject_btn = egui::Button::new(
                                    RichText::new(t("btn.inject"))
                                        .size(15.0)
                                        .color(Color32::WHITE),
                                )
                                .fill(if can_inject {
                                    C_OK
                                } else {
                                    Color32::from_rgb(50, 56, 70)
                                })
                                .min_size(egui::vec2(150.0, 38.0));
                                let iresp = ui.add_enabled(can_inject, inject_btn);
                                let iresp = if !can_inject && !inject_block.is_empty() {
                                    iresp.on_disabled_hover_text(tf(
                                        "hover.cannot_inject",
                                        &[("reason", &inject_block)],
                                    ))
                                } else {
                                    iresp
                                };
                                if hand(iresp).clicked() {
                                    self.start_inject();
                                }

                                // 「清理并恢复」：游戏通过本程序启动并已退出后可用；清理进行中时按钮文字显示状态
                                let can_cleanup = cleanup_block.is_empty();
                                let cleanup_label = if snap.cleaning {
                                    t("btn.cleaning")
                                } else {
                                    t("btn.cleanup")
                                };
                                let cleanup_btn = egui::Button::new(
                                    RichText::new(cleanup_label)
                                        .size(if snap.cleaning { 13.5 } else { 15.0 })
                                        .color(if can_cleanup {
                                            Color32::from_rgb(24, 26, 32)
                                        } else {
                                            Color32::from_rgb(150, 156, 170)
                                        }),
                                )
                                .fill(if can_cleanup {
                                    C_WARN
                                } else {
                                    Color32::from_rgb(50, 56, 70)
                                })
                                .min_size(egui::vec2(158.0, 38.0));
                                let cresp = ui.add_enabled(can_cleanup, cleanup_btn);
                                let cresp = if !can_cleanup && !cleanup_block.is_empty() {
                                    cresp.on_disabled_hover_text(tf(
                                        "hover.cannot_cleanup",
                                        &[("reason", &cleanup_block)],
                                    ))
                                } else {
                                    cresp
                                };
                                if hand(cresp).clicked() {
                                    self.confirm_cleanup = true;
                                }

                                if running && !snap.injecting {
                                    if hand(ui.add(
                                            egui::Button::new(
                                                RichText::new(t("btn.cancel")).size(14.0),
                                            )
                                            .min_size(egui::vec2(64.0, 38.0)),
                                        ))
                                        .clicked()
                                    {
                                        self.shared
                                            .lock()
                                            .unwrap()
                                            .cancel
                                            .store(true, Ordering::Relaxed);
                                    }
                                }
                            });

                            // WINMM.dll 在部署后被删除/替换（常见于杀软隔离）：持续提示，避免带着无效 FSL 进游戏
                            if let Some(loss) = snap.fsl_lost {
                                let msg = match loss {
                                    state::FslLoss::Missing => t("warn.fsl_missing"),
                                    state::FslLoss::Changed => t("warn.fsl_changed"),
                                };
                                ui.label(RichText::new(msg).color(C_ERR).size(12.5));
                            }

                            // 分步状态提示：游戏已启动 → 游戏已启动，菜单已注入；未启动时才显示无法启动的原因
                            if !running && snap.injecting == false {
                                if injected {
                                    ui.label(
                                        RichText::new(t("block.injected")).color(C_OK).size(12.5),
                                    );
                                } else if snap.game_pid.is_some() && snap.launched_by_tool {
                                    ui.label(
                                        RichText::new(t("block.game_running")).color(C_RUN).size(12.5),
                                    );
                                } else if !block_reason.is_empty() {
                                    ui.label(
                                        RichText::new(tf(
                                            "warn.cannot_start",
                                            &[("reason", &block_reason)],
                                        ))
                                        .color(C_WARN)
                                        .size(12.5),
                                    );
                                }
                            }
                            if snap.injecting {
                                ui.label(
                                    RichText::new(t("status.injecting"))
                                        .color(C_WARN)
                                        .size(12.5),
                                );
                            }
                            if snap.cleaning {
                                ui.label(
                                    RichText::new(t("status.cleaning"))
                                        .color(C_WARN)
                                        .size(12.5),
                                );
                            }

                            ui.add_space(6.0);
                            for (i, s) in snap.steps.iter().enumerate() {
                                ui.horizontal_wrapped(|ui| {
                                    // 状态图标单独着色：待执行灰空心圆 → 进行中蓝色 → 完成实心绿点 / 失败红叉
                                    let (icon, color) = match s.status {
                                        StepStatus::Pending => ("○", C_DIM),
                                        StepStatus::Running => ("◉", C_RUN),
                                        StepStatus::Ok => ("●", C_OK),
                                        StepStatus::Warn => ("⚠", C_WARN),
                                        StepStatus::Fail => ("✖", C_ERR),
                                        StepStatus::Skip => ("–", C_DIM),
                                    };
                                    ui.label(RichText::new(icon).color(color).size(14.0));
                                    ui.label(
                                        RichText::new(format!("{}. {}", i + 1, s.title())).color(
                                            match s.status {
                                                StepStatus::Pending => C_DIM,
                                                StepStatus::Ok => C_OK,
                                                StepStatus::Fail => C_ERR,
                                                _ => C_TEXT,
                                            },
                                        )
                                        .size(13.5),
                                    );
                                    if !s.detail.is_empty() {
                                        let dc = match s.status {
                                            StepStatus::Fail => C_ERR,
                                            StepStatus::Warn => C_WARN,
                                            StepStatus::Ok => C_OK,
                                            StepStatus::Running => C_RUN,
                                            _ => C_DIM,
                                        };
                                        ui.label(
                                            RichText::new(format!("— {}", s.detail))
                                                .color(dc)
                                                .size(12.5),
                                        );
                                    }
                                });
                            }

                            // 第 6 项为一般性说明（不是可检测的步骤）：注入完成后仍需在游戏内完成的剩余操作
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("·").color(C_DIM).size(14.0));
                                ui.label(
                                    RichText::new(format!("6. {}", t("step.note_remaining")))
                                        .color(C_DIM)
                                        .size(13.0),
                                );
                            });

                            });

                        // ---------------- 日志 ----------------
                        card(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(t("card4.title")).size(14.5).color(C_TEXT).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let date = state::now_date();
                                        ui.label(
                                            RichText::new(tf(
                                                "card4.autosave",
                                                &[("date", &date)],
                                            ))
                                            .size(11.0)
                                            .color(C_DIM),
                                        );
                                    },
                                );
                            });
                            ui.add_space(2.0);
                            egui::ScrollArea::vertical()
                                .id_salt("log_scroll")
                                .max_height(110.0)
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    if snap.logs.is_empty() {
                                        ui.label(
                                            RichText::new(t("card4.empty"))
                                                .color(C_DIM)
                                                .size(12.0),
                                        );
                                    }
                                    for l in &snap.logs {
                                        ui.label(
                                            RichText::new(l.render())
                                                .monospace()
                                                .size(12.0)
                                                .color(Color32::from_rgb(190, 198, 214)),
                                        );
                                    }
                                });
                        });

                        ui.add_space(4.0);
                    });
            });

        // ---------------- toast 浮层提示（脱离文档流，不推挤界面布局） ----------------
        if let Some(t) = &snap.toast {
            if t.at.elapsed() < Duration::from_secs(6) {
                let (bg, fg) = match t.kind {
                    ToastKind::Ok => (Color32::from_rgb(22, 54, 38), C_OK),
                    ToastKind::Err => (Color32::from_rgb(64, 27, 30), C_ERR),
                    ToastKind::Info => (Color32::from_rgb(26, 42, 74), C_RUN),
                };
                let remain = 6.0 - t.at.elapsed().as_secs_f32();
                // 最后 0.6 秒轻微淡出
                let alpha = if remain < 0.6 { (remain / 0.6).clamp(0.0, 1.0) } else { 1.0 };
                let fade = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * alpha) as u8);
                egui::Area::new(egui::Id::new("toast_overlay"))
                    .anchor(egui::Align2::CENTER_TOP, [0.0, 54.0])
                    .order(egui::Order::Foreground)
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame {
                            fill: fade(bg),
                            stroke: egui::Stroke::new(1.0_f32, fade(fg)),
                            inner_margin: egui::Margin::symmetric(16, 8),
                            corner_radius: egui::CornerRadius::same(8),
                            shadow: egui::epaint::Shadow {
                                offset: [0, 3],
                                blur: 14,
                                spread: 0,
                                color: Color32::from_black_alpha((120.0 * alpha) as u8),
                            },
                            ..Default::default()
                        }
                        .show(ui, |ui| {
                            ui.label(RichText::new(&t.text).color(fade(fg)).size(13.0));
                        });
                    });
            }
        }

        // ---------------- 确认弹窗：Steam 正在运行 ----------------
        if self.confirm_steam {
            let mut open = true;
            egui::Window::new(t("modal.steam.title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(t("modal.steam.line1"));
                    ui.label(t("modal.steam.line2"));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if hand(ui.button(t("btn.confirm_run"))).clicked() {
                            self.confirm_steam = false;
                            self.start_configure_steam();
                        }
                        if hand(ui.button(t("btn.cancel"))).clicked() {
                            self.confirm_steam = false;
                        }
                    });
                });
            if !open {
                self.confirm_steam = false;
            }
        }

        // ---------------- 确认弹窗：清理并恢复 ----------------
        if self.confirm_cleanup {
            let mut open = true;
            let mut run = false;
            egui::Window::new(t("modal.cleanup.title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label(
                        RichText::new(t("modal.cleanup.question"))
                            .strong()
                            .size(14.5),
                    );
                    ui.add_space(6.0);
                    ui.label(t("modal.cleanup.ops"));
                    ui.label(t("modal.cleanup.op1"));
                    ui.label(t("modal.cleanup.op2"));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if hand(ui.add(egui::Button::new(
                            RichText::new(t("btn.confirm_clean")).color(Color32::from_rgb(24, 26, 32)),
                        ).fill(C_WARN))).clicked() {
                            run = true;
                        }
                        if hand(ui.button(t("btn.cancel"))).clicked() {
                            self.confirm_cleanup = false;
                        }
                    });
                });
            if run {
                self.confirm_cleanup = false;
                self.start_cleanup_restore();
            } else if !open {
                self.confirm_cleanup = false;
            }
        }

        // ---------------- 确认弹窗：添加 Defender 排除项 ----------------
        if self.confirm_defender {
            let mut open = true;
            let mut run = false;
            let dir_txt = snap
                .game_dir
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            egui::Window::new(t("modal.defender.title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(RichText::new(t("modal.defender.question")).strong().size(14.0));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tf("modal.defender.path", &[("p", &dir_txt)]))
                            .monospace()
                            .size(12.0)
                            .color(C_DIM),
                    );
                    ui.add_space(6.0);
                    ui.label(t("modal.defender.op1"));
                    ui.label(t("modal.defender.op2"));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if hand(ui.add(
                            egui::Button::new(
                                RichText::new(t("btn.confirm_defender"))
                                    .color(Color32::from_rgb(24, 26, 32)),
                            )
                            .fill(C_ACCENT),
                        ))
                        .clicked()
                        {
                            run = true;
                        }
                        if hand(ui.button(t("btn.cancel"))).clicked() {
                            self.confirm_defender = false;
                        }
                    });
                });
            if run {
                self.confirm_defender = false;
                self.start_defender_add();
            } else if !open {
                self.confirm_defender = false;
            }
        }
    }
}

/// 悬停在按钮上时把鼠标光标切换为“手指”样式
fn hand(resp: egui::Response) -> egui::Response {
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame {
        fill: C_CARD,
        stroke: egui::Stroke::new(1.0_f32, C_BORDER),
        inner_margin: egui::Margin::same(12),
        corner_radius: egui::CornerRadius::same(8),
        ..Default::default()
    }
    .show(ui, add)
    .inner
}

/// 行内「标签 + 不可编辑路径输入框 + 选择按钮」：各行的选择按钮宽度一致、右边缘对齐。
/// 返回选择按钮是否被点击。
fn path_picker_row(
    ui: &mut egui::Ui,
    label: &str,
    path_text: &str,
    present: bool,
    btn_label: &str,
    missing_tip: &str,
    enabled: bool,
    locked_tip: &str,
) -> bool {
    const LABEL_W: f32 = 80.0;
    const BTN_W: f32 = 84.0;
    const ROW_H: f32 = 26.0;
    let mut clicked = false;
    ui.horizontal(|ui| {
        let spacing = ui.spacing().item_spacing.x;
        ui.add_sized(
            [LABEL_W, ROW_H],
            egui::Label::new(RichText::new(label).color(C_DIM).size(13.0)),
        );
        let avail = ui.available_width();
        let box_w = (avail - BTN_W - spacing).max(80.0);
        let mut txt = path_text.to_string();
        let color = if present { C_TEXT } else { C_ERR };
        let resp = ui.add_sized(
            [box_w, ROW_H],
            egui::TextEdit::singleline(&mut txt)
                .interactive(false)
                .font(egui::FontId::proportional(12.5))
                .text_color(color)
                .margin(egui::Margin::symmetric(8, 4)),
        );
        let resp = if present {
            resp.on_hover_text(path_text)
        } else {
            resp.on_hover_text(missing_tip)
        };
        let _ = resp;
        let btn = ui.add_enabled(
            enabled,
            egui::Button::new(RichText::new(btn_label).size(12.5)).min_size(egui::vec2(BTN_W, ROW_H)),
        );
        let btn = if enabled {
            btn
        } else {
            btn.on_disabled_hover_text(locked_tip)
        };
        if hand(btn).clicked() {
            clicked = true;
        }
    });
    clicked
}

fn setup_style(ctx: &egui::Context) {
    setup_fonts(ctx);
    let mut style = (*ctx.style()).clone();
    let mut vis = egui::Visuals::dark();
    vis.panel_fill = C_BG;
    vis.window_fill = C_CARD;
    vis.window_stroke = egui::Stroke::new(1.0_f32, C_BORDER);
    vis.override_text_color = Some(C_TEXT);
    vis.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, C_BORDER);
    vis.widgets.inactive.bg_fill = Color32::from_rgb(44, 50, 64);
    vis.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 45, 58);
    vis.widgets.hovered.bg_fill = Color32::from_rgb(58, 66, 84);
    vis.widgets.hovered.weak_bg_fill = Color32::from_rgb(52, 60, 78);
    vis.widgets.active.bg_fill = Color32::from_rgb(70, 80, 102);
    vis.widgets.active.weak_bg_fill = Color32::from_rgb(64, 74, 96);
    style.visuals = vis;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    ctx.set_style(style);
}

fn setup_fonts(ctx: &egui::Context) {
    let candidates = [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fd = egui::FontData::from_owned(bytes);
            fd.index = 0;
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), std::sync::Arc::new(fd));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".into());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".into());
            ctx.set_fonts(fonts);
            return;
        }
    }
}