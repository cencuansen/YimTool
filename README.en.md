# YimTool — Quick Launcher for GTA V Enhanced (YimMenuV2 + FSL)

[简体中文](README.md) | **English**

A small, ready-to-run Windows desktop app (Rust + egui, single exe, ~3 MB) that turns the old manual flow — *copy `WINMM.dll` into the game folder → open `Xenos64.exe`, pick the process, pick the DLL, inject* — into a window with three action buttons:

**Start** = deploy FSL → check Steam `-nobattleye` → launch GTA V Enhanced via Steam → wait for the game window. **Inject Menu** = available once the game window exists; click it whenever you like (usually after reaching the main menu) and `Xenos64.exe --run` injects the menu DLL. **Cleanup & Restore** = remove the deployed `WINMM.dll` from the game folder and clear `-nobattleye` from Steam launch options — only when you click it and confirm.

![YimTool UI](docs/screenshots/main-en.png)

---

## 1. Directory Layout

Layout of the unpacked app (all paths relative to the app folder):

```
YimTool\
├─ YimTool.exe                       ← Double-click to run (final build, ~3 MB)
├─ config.ini                        ← Created at runtime: custom paths + UI language (lang=en / zh-CN)
├─ logs\YYYY-MM-DD.log               ← Created at runtime: daily log files (append-only, never auto-deleted)
├─ lang\                             ← Language mapping files (key=value, editable; built-in fallback)
│  ├─ en.txt                          English (default)
│  └─ zh-CN.txt                       Simplified Chinese
├─ assets\icon.ico / icon.png        ← App icon (embedded at build time; used for window/taskbar)
├─ resources\                        ← 3 resource folders; replace a resource by overwriting its file
│  ├─ fsl\WINMM.dll                  12.2 MB (FSL)
│  ├─ injector\Xenos64.exe           1.3 MB (Xenos injector)
│  └─ menu\YimMenuV2.dll             7.2 MB (YimMenuV2 menu)
├─ src\                              ← Rust source
│  ├─ main.rs      Entry point + CLI modes (--selftest / --fix-launch / --auto / --watch-delete)
│  ├─ app.rs       egui UI
│  ├─ i18n.rs      Multi-language support (reads lang\*.txt, English default, persists choice)
│  ├─ state.rs     Shared state and background workflows
│  ├─ steam.rs     Steam dir/account detection, localconfig.vdf read/write, game launch
│  ├─ game.rs      Game folder detection, FSL deploy/cleanup, Xenos injection & verification
│  └─ win.rs       Minimal Win32 FFI (process/module/window/registry/ShellExecute)
├─ docs\screenshots\main-en.png      ← Screenshot used in README
├─ Cargo.toml / Cargo.lock / build.rs / app.manifest / .gitignore
├─ README.md                         ← 简体中文说明
└─ README.en.md                      ← English documentation (this file)
```

Total size on disk is about **29 MB**, most of which is the three resource files.

> The GitHub repository contains source code only (`resources\` and `dist\` are in `.gitignore`). Download the ready-to-run build `YimTool-v0.2-win64.zip` from **Releases**; when building from source, put the three resources into `resources\` as shown above.
Any DLL placed in `resources\menu\` can be used; if `YimMenuV2-CN.dll` is absent, the app automatically picks the first `.dll` (sorted by name) in that folder.

## 2. Usage

1. Run `YimTool.exe` (administrator rights are required — one UAC prompt — because `Xenos64.exe` requires elevation).
   - **Language**: English by default. Use the globe dropdown in the top-right corner to switch between English and 简体中文. The choice is saved to `config.ini` (`lang=`) and restored on the next launch. All text comes from `lang\en.txt` / `lang\zh-CN.txt` (`key=value`, freely editable; built-in fallbacks are used if files are missing). Switching language at runtime instantly re-translates static UI text, already-displayed step names/details, the current on-screen run log and the toast overlay (old log files on disk keep the language they were written in).
2. Three cards:
   - **① Environment**: four inline rows of *label + read-only path box + Select… button* (equal-width buttons, right-aligned) — Game folder, FSL (`WINMM.dll`), Injector (`Xenos64.exe`), Menu (DLL). Each row can be picked manually and is remembered in `config.ini` (`game_dir` / `fsl` / `xenos` / `menu`); resource rows show absolute paths and the file dialog opens in the folder of the path currently shown. A “Restore auto-detect” button appears under the game folder row after manual selection. All Select buttons are disabled while the game is running.
   - **Windows Security whitelist**: the “Security” row in card ① always shows *Game folder [Add] to whitelist [Re-check]*, which adds the game folder to Windows Security exclusions (*Virus & threat protection → Exclusions*) so deploying `WINMM.dll` is not blocked or quarantined by real-time protection. When the folder (or a parent folder) is already excluded it shows a green “Game folder is in the whitelist”. Clicking “Add” first shows a confirmation dialog; after confirming it adds the exclusion and reads it back, with failures (tamper protection, group policy, third-party AV takeover) shown on the line below and the full message on hover. “Re-check” is always available, so you can add the exclusion manually in Windows Security and then refresh the state here. **A working whitelist is a hard prerequisite for “Start”**: without it (or when it cannot be read) the Start button is disabled with the reason shown, and the backend verifies it once more before copying `WINMM.dll`.
   - **② Steam launch option -nobattleye**: shows whether the current Steam account's `LaunchOptions` contains `-nobattleye`. If not, click “Auto-configure -nobattleye”: if Steam is running you get a confirmation dialog → `steam.exe -shutdown` → back up and write `localconfig.vdf` → restart Steam.
   - **③ Start / Inject**: three action buttons plus live step list and log box.
     - **▶ Start**: runs 4 steps in one go — deploy FSL (copy `WINMM.dll`) → check Steam launch option → launch GTA V Enhanced via Steam → wait for the game window (checks for a visible window every 0.25 s, up to 180 s). Once the window appears the flow ends; **it never injects automatically**. A Cancel button is available while running.
       - **Post-deploy watchdog**: after the copy, a background watcher checks every second that `WINMM.dll` still exists in the game folder and that its size matches the FSL resource. If the file is quarantined/deleted (or replaced), it logs the event and shows a red notice immediately; if the game has not been launched yet, the flow is aborted (so you never enter the game without FSL), and the UI keeps showing the “WINMM.dll removed/replaced” warning telling you to add the game folder to Defender exclusions and retry. The watchdog stops when the game exits or when you run “Cleanup & Restore”.
     - **Inject Menu**: green button, enabled as soon as a visible game window is detected; disabled if a `YimMenuV2` console window already exists. Click it whenever you want — usually after reaching the main menu. It calls `Xenos64.exe --run` against the running `GTA5_Enhanced.exe` and verifies that the menu DLL was loaded.
     - **Cleanup & Restore**: orange button, enabled only when the game is **not running** *and* there is something to clean — `WINMM.dll` (or this tool's backup `WINMM.dll.yimtool.bak`) exists in the game folder, or Steam launch options currently contain `-nobattleye`. Otherwise it is greyed out with the reason on hover. Clicking opens a confirmation dialog (“Are you sure you want to clean the game folder and remove the launch option?”); after confirming it deletes the leftover `WINMM.dll` (restoring any backup) and removes `-nobattleye` (Steam is closed and restarted automatically if it is running). While cleaning, the label changes to “Cleaning…” with a status line; afterwards the button is disabled again.
     - **After injection**: YimMenuV2 creates a console window titled `YimMenuV2`. When this window is detected, “Start”, “Inject Menu” and “Cleanup & Restore” are all disabled, and a step-by-step notice is shown below: **Game started** (blue) → **Game started, menu injected** (green).
     - **Start disabled when**: the game is running (started by this tool or externally), the menu is already injected, no game folder is detected, the game folder is not in the Windows Security whitelist (or the whitelist cannot be read), any of the three resources is missing, Steam launch options lack `-nobattleye` (or Steam status has an error), or a flow/Steam configuration is in progress. The reason is shown below the buttons and on hover.
     - **Remaining-steps note**: the step list always ends with a sixth, informational line — “Remaining steps: enter Story Mode → open the YimMenuV2 menu → Network → Join → Public Solo Session”. It has no status dot and takes part in no detection; it is purely a hint for what to do in-game after the menu is injected.
     - **Run log**: every line in the “Run Log” box is also appended to `logs\YYYY-MM-DD.log` (local date, each line prefixed with `[YYYY-MM-DD HH:MM:SS]`), covering startup, every start-flow step, Steam configuration, injection and cleanup results. Files are split per day and never deleted automatically (delete the `logs` folder yourself if desired).
3. **No silent cleanup**: closing YimTool or the game exiting never triggers hidden cleanup/restore. Removing `WINMM.dll` and `-nobattleye` happens only after the user clicks “Cleanup & Restore” and confirms.

> About `WINMM.dll` cleanup: what gets deleted is the copy **inside the game folder** (`resources\fsl\WINMM.dll` stays as a resource). A file is only considered removable when it was deployed in this session, or `WINMM.dll.yimtool.bak` exists, or its contents match the FSL resource; a different pre-existing `WINMM.dll` is left untouched. When deploying over a different existing file, the original is backed up as `WINMM.dll.yimtool.bak` and restored on cleanup.

### Command-line options (optional)

| Option | Description |
|---|---|
| `YimTool.exe --selftest <out.txt>` | Environment detection + launch-option write logic self-test (text simulation, does not touch real files) |
| `YimTool.exe --fix-launch <out.txt>` | Write `-nobattleye` for the current Steam account directly (exit Steam first; does not start/stop Steam) |
| `YimTool.exe --auto <out.txt> [inject]` | Run the launch flow headlessly (deploy → check → launch → wait for window) and write a report; add `inject` as 3rd arg to inject once after the window appears (testing) |
| `YimTool.exe --watch-delete <game dir> <WINMM path>` | Internal helper: hidden watcher that deletes `WINMM.dll` once it is unlocked |

---

## 3. Implementation Notes & Verification

### 3.1 Detecting the game folder automatically

- The registry usually has no Enhanced path (the legacy Rockstar key points to the Legacy folder only), so detection tries, in order, the first hit wins:
  1. Folder selected manually in the UI (stored in `config.ini`)
  2. Image path of a running `GTA5_Enhanced.exe` process
  3. **Steam manifest**: Steam install dir from the registry → all libraries in `steamapps\libraryfolders.vdf` → `installdir` from `appmanifest_3240220.acf` → verify `GTA5_Enhanced.exe` exists
  4. Rockstar registry keys `...\Rockstar Games\Grand Theft Auto V Enhanced\InstallFolder*` (if present)
  5. Common-path scan (default Steam/Epic folders on each drive)
- Handles multiple drives and multiple Steam libraries without user interaction; the folder can also be picked manually in the UI.

### 3.2 Configuring Steam `-nobattleye`

- Launch options live in the active account's `Steam\userdata\<account_id>\config\localconfig.vdf` → `Software > Valve > Steam > Apps > "3240220" > "LaunchOptions"` (note the capitalised `"Apps"` node).
- The active account is parsed from `Steam\config\loginusers.vdf` (`MostRecent` / `AutoLogin`).
- Since Steam overwrites direct edits on exit, the flow is: `steam.exe -shutdown` → wait for exit → back up `localconfig.vdf.yimtool.bak` → line-precise edit (preserving indentation/newlines/other options, leaving existing `-nobattleye` untouched) → restart Steam.
- The write logic has text-level self-tests (append / already present / insert in block / create app block / CRLF, etc.).

### 3.3 Resource folders & injection

- `resources\fsl\WINMM.dll`, `resources\injector\Xenos64.exe`, `resources\menu\*.dll` are the “3 resource folders”; each can also be picked in the UI and is remembered.
- `Xenos64.exe` supports a hidden CLI: `Xenos64.exe --run <profile.xpr>` (headless; note the double dash `--run` — single-dash `-run` is ignored and opens the GUI). The app generates a temporary profile at `work\inject_profile.xpr` in the regular Xenos profile format (Existing process + Native inject), with `imagePath` pointing at the menu DLL, `procName` = `GTA5_Enhanced.exe`, working directory = the injector folder (where `Xenos.log` is also written).
- Success detection: new content in `Xenos.log` + process module snapshot check that `GTA5_Enhanced.exe` loaded the menu DLL.
- “Injected” detection enumerates visible top-level windows: the window class must be a console class (`ConsoleWindowClass` / `Cascadia_Hosting_Window_Class` / `PseudoConsoleWindow`) and the title must contain `YimMenuV2`.

### 3.4 Cleanup & restore

- Cleanup runs only after the user clicks “Cleanup & Restore” and confirms.
- If `WINMM.dll` is locked by the running game, a hidden `YimTool.exe --watch-delete` helper retries periodically, deletes the file once unlocked, restores any backup, then exits.

### 3.5 Tech stack & size

| Option | Verdict |
|---|---|
| **Rust + egui/eframe (glow)** | Chosen. Single exe **~3 MB**, no runtime dependencies, uses system Microsoft YaHei (`msyh.ttc`) for Chinese, custom dark UI |
| GPUI | Not recommended: heavier dependencies, slower builds, larger binary and higher GPU/DirectX requirements — poor fit for “small and ready to run” |
| C# WinForms | Needs .NET runtime or 60 MB+ self-contained; misses the size target |
| Tauri/Electron | Needs WebView/Chromium; too large |

- The exe embeds a `requireAdministrator` manifest via `/MANIFEST:EMBED` (child process inherits elevation, no second UAC prompt); the icon is embedded by `build.rs`.
- Build: `cargo build --release` (`opt-level="z"` + LTO + strip); dependencies are only `eframe` and `rfd`; all Win32 calls are hand-written FFI.

---

## 4. Notes / Known Limitations

- Injection timing is entirely up to the user: “Start” only deploys FSL → checks options → launches the game → waits for the window; click “Inject Menu” after reaching the main menu. Repeated clicks are allowed (e.g. retry if the menu didn't appear).
- Cleanup & restore only runs after clicking “Cleanup & Restore” and confirming; closing the app or exiting the game does not delete `WINMM.dll`.
- `-nobattleye` only covers the Steam launch option; keep the BattlEye toggle off in Rockstar Launcher settings. The UI shows a red warning if `GTA5_Enhanced_BE.exe` is running.
- Administrator rights are required (right-click → Run as administrator, or accept the UAC prompt on double-click).
- If the menu does not appear after injecting: check `resources\injector\Xenos.log` and the in-app Run Log, make sure the game reached the main menu, then click “Inject Menu” again.
- If security is handled by a third-party antivirus or group policy blocks reading exclusions, the app cannot obtain the whitelist state and “Start” stays disabled with the reason shown. Use an environment where it can be read/written, or add the exclusion manually in Windows Security and click “Re-check”.

---

## 5. Changelog

### v0.2

- **Whitelist prerequisite for “Start”**: the game folder must be successfully added to the Windows Security whitelist. Enforced both in the UI (disabled button with reason) and once more right before deploying `WINMM.dll`.
- **Whitelist row reworked**: always renders *Game folder [Add] to whitelist [Re-check]* with a uniform row height; “Add” is warning-orange, “Re-check” is always clickable so state can be refreshed after adding the exclusion manually; failures are shown on their own line.
- **Post-deploy `WINMM.dll` watchdog**: verifies every second that the file still exists and matches the FSL resource size, logging and flagging any anomaly; aborts the flow if the game has not started yet; stops after injection completes, when the game exits, or after cleanup.
- **Copy retry**: deploying `WINMM.dll` retries up to 3 times, tolerating transient file locks or scanner interference.
- **State reset**: step progress and stale details (e.g. leftover “Steam account …” lines) are reset when the game exits and after “Cleanup & Restore”.
- **Full i18n fix**: step titles and run-log lines now store i18n keys and are rendered in the current language, so switching language also re-translates past steps and log entries (previously parameterized or timestamped text stayed in the old language); the unconfigured launch-option notice now uses warning orange.
- Wording: step 5 is now “Inject menu DLL (manually, on the main menu)”.
- A sixth informational line was added to the step list: “Remaining steps: enter Story Mode → open the YimMenuV2 menu → Network → Join → Public Solo Session” (a hint only, it takes part in no detection).

### v0.1

- First release: three-button flow (Start / Inject Menu / Cleanup & Restore), four resource path rows, automatic Steam `-nobattleye` setup, `YimMenuV2` console-window injection detection, bilingual UI and per-day run logs.