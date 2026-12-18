# YimTool — GTA V 增强版 YimMenuV2 + FSL 快捷启动器

**简体中文** | [English](README.en.md)

一个开箱即用的小型 Windows 桌面程序（Rust + egui，单 exe，约 3 MB），把原来"手动复制 `WINMM.dll` → 打开 `Xenos64.exe` 选进程选 DLL → 注入"的流程收拢为三个按钮：

**「启动」** = 部署 FSL → 检查 Steam `-nobattleye` → 通过 Steam 启动 GTA V 增强版 → 等待游戏窗口出现；**「注入菜单」** = 检测到游戏窗口后可用，由用户自行决定时机，点击后通过 `Xenos64.exe --run` 注入菜单 DLL；**「清理并恢复」** = 仅由用户点击并确认后，删除游戏目录的 `WINMM.dll` 并移除 Steam 启动参数 `-nobattleye`。

![YimTool 界面](docs/screenshots/main-en.png)

---

## 1. 目录结构

解压后的程序目录（以下均相对于程序所在目录）：

```
YimTool\
├─ YimTool.exe                       ← 直接双击运行（最终程序，约 3 MB）
├─ config.ini                        ← 运行后生成：自定义路径 + 界面语言（lang=en / zh-CN）
├─ logs\YYYY-MM-DD.log               ← 运行后生成：按天分文件的运行日志（追加写入，不自动删除）
├─ lang\                             ← 语言映射文件（key=value，可自行修改文案；内置英文/中文兜底）
│  ├─ en.txt                          英文（默认）
│  └─ zh-CN.txt                       简体中文
├─ assets\icon.ico / icon.png        ← 应用图标（构建时嵌入 exe，同时用于窗口标题栏/任务栏）
├─ resources\                        ← 3 个资源目录，替换资源 = 覆盖对应文件
│  ├─ fsl\WINMM.dll                  12.2 MB（FSL）
│  ├─ injector\Xenos64.exe            1.3 MB（Xenos 注入器）
│  └─ menu\YimMenuV2.dll              7.2 MB（YimMenuV2 菜单）
├─ src\                              ← Rust 源码
│  ├─ main.rs      入口 + 命令行模式（--selftest / --fix-launch / --auto / --watch-delete）
│  ├─ app.rs       egui 界面
│  ├─ i18n.rs      多语言（读取 lang\*.txt，默认英文，切换后写入 config.ini）
│  ├─ state.rs     共享状态与后台工作流
│  ├─ steam.rs     Steam 目录/账号识别、localconfig.vdf 读写、启动游戏
│  ├─ game.rs      游戏目录检测、FSL 部署/清理、Xenos 注入与模块验证
│  └─ win.rs       精简 Win32 FFI（进程/模块/窗口/注册表/ShellExecute）
├─ docs\screenshots\main-en.png      ← README 展示截图
├─ Cargo.toml / Cargo.lock / build.rs / app.manifest / .gitignore
├─ README.md                         ← 简体中文说明（本文件）
└─ README.en.md                      ← English documentation
```

总磁盘占用约 **29 MB**（其中程序本体约 3 MB，其余为 3 份资源文件）。

> GitHub 仓库中只提交源码（`resources\` 与 `dist\` 已加入 `.gitignore`），成品运行包请到 Releases 下载 `YimTool-v0.2-win64.zip`；自行构建时请把 3 份资源按上面的结构放入 `resources\`。
`resources\menu\` 下的 DLL 可替换为新版；若不存在 `YimMenuV2-CN.dll`，程序会自动选用 `menu` 目录中按名称排序的第一个 `.dll`。

## 2. 使用方式

1. 运行 `YimTool.exe`（需要管理员权限，会弹一次 UAC —— `Xenos64.exe` 本身要求管理员）。
   - **界面语言**：默认英文，顶栏右上角可切换 English / 简体中文，选择会写入 `config.ini` 的 `lang=`，重启后保持生效。文案来自 `lang\en.txt`、`lang\zh-CN.txt`（`key=value`，可直接编辑；文件缺失时使用内嵌兜底文案）。运行时切换语言，界面静态文案、已显示的步骤名称/详情、当前运行日志和浮层提示都会按新语言即时重译（已落盘的旧日志文件保持当时语言不变）。
2. 界面三块卡片：
   - **① 环境检测**：四行「标签 + 只读路径输入框 + 选择…按钮」（按钮等宽、右侧对齐）——游戏目录、FSL（WINMM.dll）、注入器（Xenos64.exe）、菜单（DLL）。每个按钮都可手动选择文件/目录，并在 `config.ini` 中记住（`game_dir` / `fsl` / `xenos` / `menu`）；资源行显示绝对路径，选择对话框默认打开当前文件所在目录；游戏目录手动指定后下方会出现「恢复自动检测」。游戏运行中所有选择按钮禁用。
   - **安全中心白名单**：① 卡片内「安全中心」一行固定显示「将游戏目录 `[添加]` 到白名单 `[重新检查]`」，可把游戏目录加入 Windows 安全中心「病毒和威胁防护 → 排除项」，避免部署 `WINMM.dll` 时被实时防护拦截或文件被隔离。已加入（含上级目录已加入）时显示为绿色「游戏目录已在白名单中」；点击「添加」会先弹确认框说明影响，确认后执行并回读校验，失败原因（如篡改防护/组策略拒绝/第三方杀软接管）显示在下方并可悬停查看完整信息。「重新检查」始终可点，可在 Windows 安全中心手动添加后回到这里刷新状态。**「启动」的前置条件就是白名单已生效**：未加入或无法读取白名单时启动按钮禁用并给出原因，点击启动时后端还会再实时校验一次，避免复制 `WINMM.dll` 时被拦。
   - **② Steam 启动参数 -nobattleye**：显示当前 Steam 账号的 `LaunchOptions` 是否包含 `-nobattleye`。未配置时点「自动配置 -nobattleye」：若 Steam 正在运行，会弹窗确认 → 自动 `steam.exe -shutdown` → 备份并写入 `localconfig.vdf` → 重新启动 Steam。
   - **③ 启动 / 注入**：三个操作按钮，步骤进度实时显示，日志框输出运行记录。
     - **「▶ 启动」**：一次完成 4 步 —— 部署 FSL（复制 `WINMM.dll`）→ 检查 Steam 启动参数 → 通过 Steam 启动 GTA V 增强版 → 等待游戏窗口出现（每 0.25 秒检测可见窗口，最长等 180 秒）。窗口出现后启动流程即结束，**不会自动注入**。流程运行中可点「取消」。
       - **部署后看护**：复制完成后会启动后台看护，每秒检查游戏目录中的 `WINMM.dll` 是否仍存在且大小与 FSL 资源一致。若被杀软隔离/删除（或内容被替换），立即写日志并弹出红色提示；若此时游戏尚未启动，启动流程会中止（避免不带 FSL 进游戏），并在界面持续显示「WINMM.dll 已被删除/替换」的警告，提示先把游戏目录加入 Defender 排除项再重试。看护在游戏退出或用户执行「清理并恢复」后自动结束。
     - **「注入菜单」**：绿色按钮，只要检测到游戏可见窗口即可点击；若已存在 `YimMenuV2` 控制台窗口则禁用。由用户自行决定时机（一般等游戏进入主菜单后点）。点击后对运行中的 `GTA5_Enhanced.exe` 调用 `Xenos64.exe --run` 注入菜单 DLL 并验证模块是否加载。
     - **「清理并恢复」**：橙色按钮，仅在游戏**未运行**、且游戏目录存在 `WINMM.dll`（含本工具备份）或 Steam 启动参数含 `-nobattleye` 时可用（否则灰色并提示原因）。点击后弹出确认框「是否确认清理游戏目录并移除启动参数？」，确认后删除游戏目录残留的 `WINMM.dll`（有备份则恢复）并从 Steam 启动参数中移除 `-nobattleye`（Steam 运行时自动临时退出并重启）。清理期间按钮文字变为「正在清理…」并显示状态提示，完成后按钮自动禁用。
     - **注入后禁用**：注入菜单成功后 YimMenuV2 会创建标题为 `YimMenuV2` 的控制台窗口；检测到该窗口时，「启动」「注入菜单」「清理并恢复」三个按钮全部禁用，并在按钮下方分步提示「游戏已启动」→「游戏已启动，菜单已注入」。
     - **启动按钮禁用条件**：游戏正在运行（本次启动或非本会话启动）、菜单已注入、未检测到游戏目录、游戏目录未加入安全中心白名单（或无法读取白名单）、三个资源缺任意一个、Steam 启动参数不含 `-nobattleye`（或 Steam 状态异常）、流程运行中/Steam 配置操作中；按钮呈灰色不可点击，并显示具体原因。
     - **剩余步骤提示**：步骤列表末尾固定显示第 6 条一般性说明——「剩余步骤：进入故事模式 → 呼出 YimMenuV2 菜单 → 网络 → 加入 → 公开单人战局」。它只是操作提示，没有状态圆点、不参与任何检测（注入完成后由用户在游戏内自行操作）。
     - **运行日志落盘**：界面「运行日志」区的每一行都会同步追加写入 `logs\YYYY-MM-DD.log`（本地日期，每行带 `[YYYY-MM-DD HH:MM:SS]` 时间戳），包括启动记录、启动流程每一步、Steam 参数配置、注入以及清理结果；按天分文件、跨次启动保留，不会自动删除（可自行清理 `logs` 目录）。卡片右上角会显示当前日志文件名。
3. **不自动清理**：关闭 YimTool 或游戏退出时均不执行任何静默清理/恢复操作；`WINMM.dll` 的删除与 Steam 启动参数 `-nobattleye` 的移除只在用户点击「清理并恢复」按钮并确认后执行。清理结果写入当天日志。

> 关于删除 `WINMM.dll`：删除的是部署到**游戏目录**里的 `WINMM.dll`（`resources\fsl\WINMM.dll` 作为资源保留）。判定条件：本次会话部署过 / 存在本工具创建的 `WINMM.dll.yimtool.bak` / 文件内容与 FSL 资源一致；如果游戏目录里是内容不同的其他 `WINMM.dll`，不会被误删。部署时若发现内容不同的同名文件，会先备份为 `WINMM.dll.yimtool.bak`，清理时自动还原。

### 命令行参数（可选）

| 参数 | 说明 |
|---|---|
| `YimTool.exe --selftest <out.txt>` | 环境检测 + 启动参数写入逻辑自检（在文本上模拟，不改真实文件） |
| `YimTool.exe --fix-launch <out.txt>` | 直接给当前 Steam 账号写入 `-nobattleye`（需先退出 Steam，不自动开关 Steam） |
| `YimTool.exe --auto <out.txt> [inject]` | 无界面执行启动流程（部署→检查→启动→等窗口）并输出日志；带第 3 个参数 `inject` 时窗口出现后再自动注入一次（测试用） |
| `YimTool.exe --watch-delete <游戏目录> <WINMM路径>` | 内部使用：占用解除后删除 `WINMM.dll` 的守护进程 |

---

## 3. 实现说明与验证

### 3.1 自动检测游戏目录

- 注册表通常没有增强版路径（旧版 Rockstar 键只指向 Legacy 目录），因此按以下顺序检测，任一成功即采用：
  1. 用户在界面中手动选择的目录（保存在 `config.ini`）
  2. 运行中的 `GTA5_Enhanced.exe` 进程映像路径
  3. **Steam 清单**：从注册表读取 Steam 安装目录 → 解析 `steamapps\libraryfolders.vdf` 中的所有库 → 读取 `appmanifest_3240220.acf` 的 `installdir` → 校验 `GTA5_Enhanced.exe` 存在
  4. Rockstar 注册表键 `...\Rockstar Games\Grand Theft Auto V Enhanced\InstallFolder*`（如存在）
  5. 常见路径扫描（各盘 Steam/Epic 默认目录）
- 支持多磁盘、多 Steam 库，无需用户干预即可定位；也可在界面中手动指定。

### 3.2 自动配置 Steam `-nobattleye`

- 启动参数保存在当前活动账号的 `Steam\userdata\<account_id>\config\localconfig.vdf` → `Software > Valve > Steam > Apps > "3240220" > "LaunchOptions"`（注意节点名首字母大写 `"Apps"`）。
- 活动账号从 `Steam\config\loginusers.vdf`（`MostRecent` / `AutoLogin`）解析。
- Steam 运行期间直接改文件会被退出时的写回覆盖，因此流程为：`steam.exe -shutdown` → 等待进程退出 → 备份 `localconfig.vdf.yimtool.bak` → 行级精确写入（保留原有缩进/换行/其他参数，已有则保持）→ 重新启动 Steam。
- 写入逻辑提供文本级自检（追加 / 已存在 / 块内插入 / 新建应用块 / CRLF 等用例）。

### 3.3 资源目录与自动注入

- `resources\fsl\WINMM.dll`、`resources\injector\Xenos64.exe`、`resources\menu\*.dll` 即"3 个资源目录"，均可在界面中另行选择并记住。
- `Xenos64.exe` 支持隐藏命令行：`Xenos64.exe --run <profile.xpr>`（无界面执行；注意是双横线 `--run`，单横线 `-run` 会被忽略并弹出 GUI）。程序按 Xenos 现有 profile 格式动态生成临时 profile 到 `work\inject_profile.xpr`（Existing 进程 + Native inject），`imagePath` 指向菜单 DLL，`procName` 为 `GTA5_Enhanced.exe`，工作目录设为注入器目录（`Xenos.log` 也落在这里）。
- 注入成功判定：读取 `Xenos.log` 新增内容 + 通过进程模块快照检查 `GTA5_Enhanced.exe` 已加载菜单 DLL。
- 是否"已注入"通过枚举可见顶层窗口判定：窗口类为控制台类（`ConsoleWindowClass` / `Cascadia_Hosting_Window_Class` / `PseudoConsoleWindow`）且标题包含 `YimMenuV2`。

### 3.4 清理与恢复

- 清理仅在用户点击「清理并恢复」并确认后执行。
- 若 `WINMM.dll` 被运行中的游戏占用，会派生隐藏的 `YimTool.exe --watch-delete` 进程定时重试，占用解除后删除文件并还原备份，完成后自行退出。

### 3.5 技术栈与体积

| 方案 | 结论 |
|---|---|
| **Rust + egui/eframe（glow）** | 采用。单 exe 约 **3 MB**，无运行时依赖，中文使用系统自带微软雅黑（`msyh.ttc`），自绘深色界面 |
| GPUI | 不推荐：依赖多、编译慢、产物体积与显卡/DirectX 要求更高，不符合"小体积开箱即用" |
| C# WinForms | 需 .NET 运行时或自包含 60 MB+，不符合体积目标 |
| Tauri/Electron | 需 WebView 或 Chromium，体积大 |

- 可执行文件通过 `/MANIFEST:EMBED` 内嵌 `requireAdministrator` 清单（子进程继承提权，不再二次弹 UAC），图标由 `build.rs` 嵌入。
- 构建：`cargo build --release`（`opt-level="z"` + LTO + strip）；依赖仅 `eframe`、`rfd`，Win32 调用为手写 FFI。

---

## 4. 注意事项 / 已知限制

- 注入时机完全由用户决定：「启动」按钮只负责 部署 FSL → 检查参数 → 启动游戏 → 等待窗口出现；等游戏进入主菜单后手动点击「注入菜单」，支持重复点击（例如菜单未出现时重试）。
- 清理与恢复只在用户点击「清理并恢复」并确认后执行；关闭程序或游戏退出不会自动删除 `WINMM.dll`。
- `-nobattleye` 只解决 Steam 启动参数；Rockstar Launcher 设置里的 BattlEye 开关仍需保持关闭。检测到 `GTA5_Enhanced_BE.exe` 运行时界面会红色告警。
- 工具需要管理员权限运行（右键 → 以管理员身份运行 / 双击确认 UAC 即可）。
- 若注入后菜单未显示：查看 `resources\injector\Xenos.log` 与界面「运行日志」，确认游戏已进入主菜单后再点一次「注入菜单」重试。
- 如果机器上的安全防护被第三方杀软接管、或组策略禁止读取排除项，程序拿不到白名单状态，此时「启动」会一直禁用并提示原因；请改用能读写的环境、或在 Windows 安全中心手动加入白名单后点「重新检查」。

---

## 5. 变更记录

### v0.2

- **安全中心白名单前置校验**：「启动」要求游戏目录已成功加入白名单；界面禁用 + 点击后再实时校验双重保障，未加入时不再尝试复制 `WINMM.dll`。
- **白名单行重做**：固定显示「将游戏目录 `[添加]` 到白名单 `[重新检查]`」，统一行高对齐，「添加」用警示橙黄；「重新检查」始终可点，便于手动添加后刷新状态；失败原因单独一行展示。
- **`WINMM.dll` 部署后看护**：每秒校验文件存在且大小一致，异常即写日志 + 红色提示；游戏尚未启动时中止流程；看护在注入完成、游戏退出或清理后自动结束。
- **复制重试**：`WINMM.dll` 复制失败自动重试 3 次，降低临时的文件占用/扫描抖动导致的失败。
- **状态重置**：游戏退出、以及执行「清理并恢复」后，步骤进度与旧详情（含 `Steam account …` 之类残留）统一重置。
- **多语言彻底修复**：步骤名与运行日志改为保存 i18n key、渲染时按当前语言生成，切换语言后历史步骤与日志随之重译（此前带参数或带时间戳的文本会残留旧语言）；启动参数未配置的提示改用警示橙黄。
- 文案调整：第 5 步改为「注入菜单 DLL（在主菜单界面手动注入）」。
- 步骤列表新增第 6 条一般性说明「剩余步骤：进入故事模式 → 呼出 YimMenuV2 菜单 → 网络 → 加入 → 公开单人战局」（仅提示，不参与检测）。

### v0.1

- 首个版本：三按钮流程（启动 / 注入菜单 / 清理并恢复）、四行资源路径选择、Steam `-nobattleye` 自动配置、`YimMenuV2` 控制台窗口判定已注入、中英双语界面与运行日志落盘。