# YimTool — GTA V 增强版 YimMenuV2 + FSL 快捷启动器

一个开箱即用的小型 Windows 桌面程序（Rust + egui，单 exe，约 3 MB），把原来"手动复制 `WINMM.dll` → 打开 `Xenos64.exe` 选进程选 DLL → 注入"的流程收拢为两个按钮：

**「启动」= 部署 FSL → 检查 Steam `-nobattleye` → 通过 Steam 启动 GTA V 增强版 → 等待游戏窗口出现；「注入菜单」= 由用户自行决定时机，点击后 `Xenos64.exe --run` 注入 `YimMenuV2-CN.dll`；关闭程序时自动删除游戏目录的 `WINMM.dll`。**

---

## 1. 目录结构

```
D:\YimTool\
├─ YimTool.exe                       ← 直接双击运行（最终程序，约 3.11 MB）
├─ config.ini                        ← 运行后生成：手动游戏目录（可空）+ 界面语言 lang=en / zh-CN
├─ logs\YYYY-MM-DD.log               ← 运行后生成：运行日志落盘（按天分文件，追加写入，不自动删除）
├─ lang\                             ← 语言映射文件（key=value，可自行修改文案；内置英文/中文兜底）
│  ├─ en.txt                          英文（默认）
│  └─ zh-CN.txt                       简体中文
├─ assets\icon.ico                 ← 应用图标（build.rs 自动嵌入 exe 图标资源，同时用于窗口标题栏/任务栏）
├─ resources\                        ← 3 个资源目录，替换资源 = 覆盖对应文件
│  ├─ fsl\WINMM.dll                  12.2 MB（FSL）
│  ├─ injector\Xenos64.exe            1.3 MB（Xenos 注入器）
│  └─ menu\YimMenuV2-CN.dll          10.8 MB（YimMenuV2 中文版）
├─ src\                              ← Rust 源码
│  ├─ main.rs      入口 + 命令行模式（--selftest / --fix-launch / --auto / --watch-delete）
│  ├─ app.rs       egui 界面
│  ├─ i18n.rs      多语言（读取 lang\*.txt，默认英文，切换后写入 config.ini）
│  ├─ state.rs     共享状态与后台工作流
│  ├─ steam.rs     Steam 目录/账号识别、localconfig.vdf 读写、启动游戏
│  ├─ game.rs      游戏目录检测、FSL 部署/清理、Xenos 注入与模块验证
│  └─ win.rs       精简 Win32 FFI（进程/模块/窗口/注册表/ShellExecute）
├─ Cargo.toml / Cargo.lock / build.rs / app.manifest / .gitignore
└─ README.md
```

总磁盘占用约 **28.1 MB**（其中程序本体 2.90 MB，其余为 3 份资源副本）。
> GitHub 仓库中只提交源码（`resources\` 与 `dist\` 已加入 `.gitignore`），成品运行包请到 Releases 下载 `YimTool-v0.1-win64.zip`；自行构建时请把 3 份资源按上面的结构放入 `resources\`。
`resources\menu\` 下的 DLL 可替换为新版；若不存在 `YimMenuV2-CN.dll`，程序会自动选用 `menu` 目录中按名称排序的第一个 `.dll`。

## 2. 使用方式

1. 双击 `D:\YimTool\YimTool.exe`（需要管理员权限，会弹一次 UAC —— `Xenos64.exe` 本身要求管理员）。
   - **界面语言**：默认英文，顶栏右上角可切换 English / 简体中文，选择会写入 `config.ini` 的 `lang=`，重启后保持生效。文案来自 `lang\en.txt`、`lang\zh-CN.txt`（`key=value`，可直接编辑；文件缺失时使用内嵌兜底文案）。运行时切换语言，界面静态文案、已显示的步骤名称/详情、当前运行日志和浮层提示都会按新语言即时重译（已落盘的旧日志文件保持当时语言不变）。
2. 界面三块卡片：
   - **① 环境检测**：四行「标签 + 只读路径输入框 + 选择…按钮」（按钮等宽、右侧对齐）——游戏目录、FSL（WINMM.dll）、注入器（Xenos64.exe）、菜单（DLL）。每个按钮都可手动选择文件/目录，并在 `config.ini` 中记住（`game_dir` / `fsl` / `xenos` / `menu`）；游戏目录手动指定后下方会出现「恢复自动检测」。
   - **② Steam 启动参数 -nobattleye**：显示当前 Steam 账号的 `LaunchOptions` 是否包含 `-nobattleye`。未配置时点「自动配置 -nobattleye」：若 Steam 正在运行，会弹窗确认 → 自动 `steam.exe -shutdown` → 备份并写入 `localconfig.vdf` → 重新启动 Steam。
   - **③ 启动 / 注入**：两个主按钮，步骤进度实时显示，日志框输出运行记录。
     - **「▶ 启动」**：一次完成 4 步 —— 部署 FSL（复制 `WINMM.dll`）→ 检查 Steam 启动参数 → 通过 Steam 启动 GTA V 增强版 → 等待游戏窗口出现（每 0.25 秒检测可见窗口，最长等 180 秒）。窗口出现后启动流程即结束，**不会自动注入**，提示「进入主菜单后点击注入菜单」。流程运行中可点「取消」。
     - **「清理并恢复」**：橙色按钮，仅在游戏**未运行**、且游戏目录存在 `WINMM.dll`（含本工具备份）或 Steam 启动参数含 `-nobattleye` 时可用（否则灰色并提示原因）。点击后弹出确认框「是否确认清理游戏目录并移除启动参数？」，确认后删除游戏目录残留的 `WINMM.dll`（有备份则恢复）并从 Steam 启动参数中移除 `-nobattleye`（Steam 运行时自动临时退出并重启）。若游戏是通过本程序启动的，游戏**完全退出后会自动静默执行同样的清理恢复**：按钮文字变为「正在清理…」、下方显示清理状态，完成后按钮自动禁用。
     - **注入后禁用**：注入菜单成功后 YimMenu 会创建控制台窗口；检测到该窗口（或游戏进程已加载菜单模块）时，「启动」「注入菜单」「清理并恢复」三个按钮全部禁用。若游戏正在运行但不是本次 YimTool 启动的，这三个按钮同样全部禁用。
     - **「注入菜单」**：绿色主按钮，由用户自行决定时机（一般等游戏进入主菜单后点）。点击后对当前运行中的 `GTA5_Enhanced.exe` 调用 `Xenos64.exe --run` 注入 YimMenu DLL 并验证模块是否加载。未运行游戏、缺少 Xenos64.exe/菜单 DLL、启动流程进行中或正在注入时按钮为灰色不可点，并提示原因。
     - **禁用条件（启动）**：未检测到游戏目录、三个资源缺任意一个、Steam 启动参数不含 `-nobattleye`（或 Steam 状态异常）、流程运行中/Steam 配置操作中，按钮呈灰色不可点击，下方橙色提示具体原因，鼠标悬停也会显示原因。
     - 辅助按钮：「仅部署 FSL」「仅启动游戏」「移除 FSL」。
     - **运行日志落盘**：界面「运行日志」区的每一行都会同步追加写入 `logs\YYYY-MM-DD.log`（UTC+8 日期，每行带 `[YYYY-MM-DD HH:MM:SS]` 时间戳），包括启动记录、启动流程每一步、Steam 参数配置、注入以及退出清理结果；按天分文件、跨次启动保留，不会自动删除（可自行清理 `logs` 目录）。卡片右上角会显示当前日志文件名。
3. **不自动清理**：关闭 YimTool 或游戏退出时均不再执行任何静默清理/恢复操作；`WINMM.dll` 的删除与 Steam 启动参数 `-nobattleye` 的移除只在用户点击「清理并恢复」按钮并确认后执行。清理结果写入当天日志（`logs\YYYY-MM-DD.log`）。

> 关于"退出时删除 WINMM.dll"：删除的是部署到**游戏目录**里的 `WINMM.dll`（`resources\fsl\WINMM.dll` 作为资源保留）。判定条件：本次会话部署过 / 存在本工具创建的 `WINMM.dll.yimtool.bak` / 文件内容与 FSL 资源一致；如果游戏目录里是内容不同的其他 `WINMM.dll`，不会被误删。部署时若发现内容不同的同名文件，会先备份为 `WINMM.dll.yimtool.bak`，删除时自动还原。

### 命令行参数（可选）

| 参数 | 说明 |
|---|---|
| `YimTool.exe --selftest <out.txt>` | 环境检测 + 启动参数写入逻辑自检（在文本上模拟，不改真实文件） |
| `YimTool.exe --fix-launch <out.txt>` | 直接给当前 Steam 账号写入 `-nobattleye`（需先退出 Steam，不自动开关 Steam） |
| `YimTool.exe --auto <out.txt> [inject]` | 无界面执行启动流程（部署→检查→启动→等窗口）并输出日志；带第 3 个参数 `inject` 时窗口出现后再自动注入一次（测试用） |
| `YimTool.exe --watch-delete <游戏目录> <WINMM路径>` | 内部使用：占用解除后删除 `WINMM.dll` 的守护进程 |

---

## 3. 可行性分析与实测验证（2026-12-18 本机实测）

### 3.1 自动获取游戏目录 —— 可行，已实测

本机 GTA V 增强版（Steam AppID **3240220**）位于 `D:\Steam\steamapps\common\Grand Theft Auto V Enhanced`。

- **注册表没有增强版路径**：`HKLM\SOFTWARE\WOW6432Node\Rockstar Games\Grand Theft Auto V` 里的 `InstallFolderSteam` 只指向旧版目录；不存在 `Grand Theft Auto V Enhanced` 键。
- 采用的检测顺序（任一成功即返回，并显示来源）：
  1. 用户手动指定的目录（`config.ini`）
  2. 运行中的 `GTA5_Enhanced.exe` 进程映像路径
  3. **Steam 清单**：`HKCU\Software\Valve\Steam\SteamPath` → `steamapps\libraryfolders.vdf` 的所有库 → `appmanifest_3240220.acf` → `installdir` → 校验 `GTA5_Enhanced.exe` 存在 ✔（本机命中，来源「Steam 清单」）
  4. Rockstar 注册表键 `...\Rockstar Games\Grand Theft Auto V Enhanced\InstallFolder*`（如安装方式写入了该键）
  5. 常见路径扫描（各盘 Steam/Epic 默认目录）
- 结论：**无需用户干预即可稳定定位**；换盘、多 Steam 库也能通过 `libraryfolders.vdf` 覆盖。

### 3.2 自动配置 Steam `-nobattleye` —— 可行，已实测写入

- 启动参数存储在活动账号的 `Steam\userdata\<account_id>\config\localconfig.vdf` → `Software > Valve > Steam > Apps > "3240220" > "LaunchOptions"`（注意节点名首字母大写 `"Apps"`）。
- 活动账号从 `Steam\config\loginusers.vdf`（`MostRecent` / `AutoLogin`）解析：本机 → `china_sandi`（SandiOrz，account_id `403826075`）；原值已含 `-nobattleye`。
- Steam 运行期间直接改文件会被 Steam 退出时覆盖，因此程序流程为：`steam.exe -shutdown` → 等待进程退出 → 备份 `localconfig.vdf.yimtool.bak` → 行级精确写入（保留原有缩进/换行/其他参数，已有则追加）→ 重新启动 Steam（经 explorer 以普通权限拉起）。
- **实测**：临时移除真实 `localconfig.vdf` 中的 `LaunchOptions` → 执行 `--fix-launch` → 写回 `<TAB><TAB><TAB><TAB><TAB><TAB>"LaunchOptions"<TAB><TAB>"-nobattleye"` → 重启 Steam 后再次检测仍为 `-nobattleye` ✔。`--selftest` 的 6 项文本用例（追加/已存在/块内插入/新建应用块/CRLF/真实文件副本）全部 PASS。

### 3.3 3 个资源目录与自动注入 —— 可行，已端到端实测

- `resources\fsl\WINMM.dll`、`resources\injector\Xenos64.exe`、`resources\menu\YimMenuV2-CN.dll` 即"3 个资源目录"。
- `Xenos64.exe` 支持隐藏命令行：`Xenos64.exe --run <profile.xpr>`（无界面执行；注意是双横线 `--run`，单横线 `-run` 会被忽略并弹出 GUI）。程序按现有 `XenosCurrentProfile.xpr` 的同样格式（Existing 进程 + Native inject）动态生成临时 profile 到 `work\inject_profile.xpr`，`imagePath` 指向工具内资源 DLL，`procName` 为 `GTA5_Enhanced.exe`，工作目录设为 `resources\injector`（`Xenos.log` 也落在这里）。
- 注入成功判定：读取 `Xenos.log` 新增内容 + 用 `CreateToolhelp32Snapshot` 检查 `GTA5_Enhanced.exe` 模块列表中出现菜单 DLL。
- **实测（`--auto` 无界面全流程）**：
  `13:41:06` 部署 WINMM.dll（12.2 MB）→ 校验 `-nobattleye` 通过 → 发送 `steam://rungameid/3240220` → `13:41:44` 检测到 `GTA5_Enhanced.exe`（PID 17532，无 BattlEye 进程）→ `13:42:05` 捕获到游戏窗口 → 延迟 40 秒 → `13:42:47` Xenos 注入 `D:\YimTool\resources\menu\YimMenuV2-CN.dll` → **确认模块已在游戏进程加载，五步全部 Ok**。

### 3.4 退出自动删除 WINMM.dll —— 可行，已实测

- 关闭窗口（`WM_CLOSE` → `close_requested` 钩子）同步执行清理；文件被运行中的游戏占用时 `remove_file` 失败 → 派生 `YimTool.exe --watch-delete` 隐藏进程（`CREATE_NO_WINDOW`），每 1.5 秒重试，游戏退出后删除并还原备份。
- **实测**：
  - 游戏未运行时关闭窗口：当天日志记录「退出清理：已删除游戏目录中的 WINMM.dll」✔；
  - 游戏运行中退出（`--auto` 结束后）：先记录「WINMM.dll 被占用 → 已启动后台清理进程」，随后结束游戏进程，数秒内 `WINMM.dll` 自动消失、守护进程自行退出 ✔。

### 3.5 技术栈与体积

| 方案 | 结论 |
|---|---|
| **Rust + egui/eframe（glow）** | 采用。单 exe **2.90 MB**，无任何运行时依赖，中文用系统自带微软雅黑（`msyh.ttc`），自绘现代深色界面 |
| GPUI | 不推荐：依赖多、编译慢、产物体积与显卡/DirectX 要求更高，对"小体积开箱即用"不划算 |
| C# WinForms | 需 .NET 运行时（框架依赖）或自包含 60 MB+；不符合体积目标 |
| Tauri/Electron | 需 WebView 或 Chromium，体积大 |

- 可执行文件通过 `/MANIFEST:EMBED` 内嵌 `requireAdministrator` 清单（`Xenos64.exe` 本身 manifest 也是 `requireAdministrator`，本程序已提权，子进程继承权限不再二次弹 UAC）。
- 构建：`cargo build --release`（`opt-level="z"` + LTO + strip）；依赖仅 `eframe`、`rfd`，Win32 调用为手写 FFI（不依赖 windows-sys）。

---

## 4. 注意事项 / 已知限制

- 注入时机完全由用户决定：「启动」按钮只负责 部署 FSL → 检查参数 → 启动游戏 → 等待窗口出现；等游戏进入主菜单后手动点击「注入菜单」，支持重复点击（例如菜单未出现时重试）。
- 程序退出即删除 `WINMM.dll`（FSL 不再随游戏加载）；若还需新开游戏，重新运行本工具即可。FSL 的存档在 `WINMM.dll` 不存在时不会生效，这是按需求实现的行为。
- `-nobattleye` 只解决 Steam 启动参数；Rockstar Launcher 设置里的 BattlEye 开关仍需保持关闭。检测到 `GTA5_Enhanced_BE.exe` 运行时界面会红色告警。
- 工具需要管理员权限运行（右键 → 以管理员身份运行 / 双击确认 UAC 即可）。
- 若注入后菜单未显示：查看 `resources\injector\Xenos.log` 与界面「运行日志」，确认游戏已进入主菜单后再点一次「注入菜单」重试。