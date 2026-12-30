# Design

## Context

Winc 0.4.0 提供代码插件机制：主进程为独立可执行文件，经 stdin/stdout 以 `Content-Length` 分帧的 JSON-RPC 2.0 与 Winc 通信；官方 `winc-plugins` 仓库提供 Rust 侧公共 crate `winc-plugin`（`serve`、`Handler`、`Host`、页面节点构造与传输）。插件能力受清单约束：`contributes.pages/menus/buttons/settings/keybindings/commands`、`main` 进程声明、`permissions` 权限声明，以及 `when.projectFiles` 对侧栏页面/菜单/按钮的可见性门控。

本插件模仿 `Natizyskunk/vscode-sftp`。经源码分析（`src/modules/config.ts`、`src/core/fs/*`、`src/core/remote-client/*`、`src/fileHandlers/transfer/*`），其真实协议实现是：SFTP 基于 `ssh2`，FTP/FTPS 基于 `ftp`（`protocol` 仅 `sftp`/`ftp`/`local`，FTPS 由 `protocol:"ftp"` + `secure` 控制），并有一套明确的协议差异处理。完整需求见 `specs/` 下五个能力规格。

```text
+------------------------------------------------------------+
|                      Winc 主进程 (Rust)                     |
|  winc/render, winc/update, winc/click, winc/documentSaved  |
|  winc/readFile (含 unsaved:true), winc/writeFile, watchFiles|
+----------------------------+-------------------------------+
                             | JSON-RPC 2.0 (Content-Length)
+----------------------------v-------------------------------+
|                 winc-sftp 插件进程 (Rust)                  |
|  +-------------+  +--------------+  +-------------------+  |
|  | Config      |  | Connection   |  | Transfer Engine   |  |
|  | .winc/      |  | SFTP / FTP / |  | queue, sync,      |  |
|  | sftp.json   |  | FTPS / local |  | watcher, atomic   |  |
|  | configs     |  | auth, hop    |  | upload, cancel    |  |
|  +-------------+  +------+-------+  +---------+---------+  |
|  +-------------+         |                    |            |
|  | Remote      |---------+--------------------+            |
|  | Explorer    |  native tree + footer actions            |
|  | Page        |                                          |
|  +-------------+  +--------------+  +-------------------+  |
|  | Actions /   |  | Auth /       |  | Status / Log Page |  |
|  | Commands    |  | Secrets      |  | notifications     |  |
|  +-------------+  +--------------+  +-------------------+  |
+----------------------------+-------------------------------+
                             | SSH / FTP(S)
                     +-------v--------+
                     | Remote Server  |
                     +----------------+
```

## Goals / Non-Goals

**Goals:**
- 在 Winc 中复刻 VS Code SFTP 插件的核心工作流：保存自动上传、上传/下载、目录同步、远程浏览器、Diff、多配置与忽略规则；按要求不提供 Profile 概念。
- 同时支持 SFTP、FTP、FTPS，并兼容原插件的 `local` 后端与配置字段语义；三种网络协议共用同一套传输引擎与 UI。
- 严格遵循轻量原则：非配置项目零界面、零常驻进程；配置项目仅在用户实际使用后驻留。
- **仅支持 Winc 本地工作区**；Winc SSH 远程工作区不支持（Winc 插件协议未提供远程目录/元数据 API，且插件主进程始终在本机运行）。
- 全平台可构建（macOS/Linux/Windows × x64/arm64），清单可通过 `winc plugin check`；中英文词条完整、通知与调试日志本地化；按 `plugins/sftp/` 仓库规范与多插件独立版本/独立 tag 流程发布到 Winc Registry。

**Non-Goals:**
- 不做任意 HTML/Webview UI，所有界面用 Winc 页面节点实现。
- 不复制 VS Code 的每行右键菜单（Winc 页面不支持），用 Winc 原生 `tree` 节点加底部选中项操作栏替代（自定义行在 Winc 横排布局中会把多个无固定宽度子节点平分宽度并换行，导致错位）。
- 不支持 VS Code `remote` 字段引用的 `remotefs.remote` 外部配置（加载时明确报错），也不支持 Winc SSH 远程工作区作为工作区（见 4. 工作区兼容）；不复制 VS Code 全局设置 `sftp.printDebugLog` 之外的所有编辑器集成行为，仅以插件设置承载 `debug`/`printDebugLog`/`downloadWhenOpenInRemoteExplorer`。
- 不在本阶段实现凭据持久化存储（密码仅会话内提示与缓存）。

## Protocol Analysis

| 维度 | SFTP | FTP | FTPS | local（兼容后端） |
| --- | --- | --- | --- | --- |
| 传输层 | SSH（`ssh2` → Rust 侧 `russh`） | 明文 TCP（`ftp` → `suppaftp`） | FTP + TLS（`secure`：`true`/`"control"`/`"implicit"`，`secureOptions`） | 本地文件系统 |
| 默认端口 | 22 | 21 | 显式/控制模式 21；隐式通常 990 | 无 |
| 认证 | 密码、私钥+口令、agent、keyboard-interactive、ssh config | username/password | 同 FTP | 无 |
| 跳板 `hop` | 支持对象/数组，多跳；每跳私钥从上一跳文件系统读 | 不支持 | 不支持 | 不支持 |
| 并发 | `concurrency`（默认 4），并受 `limitOpenFilesOnRemote` 句柄上限约束（默认 222，最小 127） | 控制通道命令串行，**有效并发强制为 1** | 同 FTP | 受调度并发限制 |
| 保活/超时 | keepalive 30s×2，`connectTimeout`（默认 10s；交互认证 ≥60s），`algorithms` 覆盖 | `connTimeout`/`pasvTimeout` 用 `connectTimeout`，keepalive 10s，`passive` 被动模式 | 同 FTP + TLS 握手超时/证书校验 | 无 |
| 列表 | `readdir`/`lstat` | LIST 解析，跳过无法解析项与 `.`/`..`，Windows 模式回退 0o666 | 同 FTP | `read_dir`/`symlink_metadata` |
| 时间戳 | 秒级 `mtime`，可用 `futimes` 保留时间 | LIST 时间（分钟精度/服务器时区），`remoteTimeOffsetInHours` 补偿；`MFMT` 尽力设置时间，不支持时告警一次 | 同 FTP | 系统时间 |
| 权限位 | `chmod`/`fchmod`；未配置 `filePerm`/`dirPerm` 时尽量保留目标模式，目标不存在回退源模式 | `SITE CHMOD <octal>`，不支持时忽略并记录 | 同 FTP | 本地 `set_permissions`（POSIX 平台） |
| 上传临时文件 | `useTempFile` → 写 `<目标>.new` 再重命名；`openSsh` → `posix-rename@openssh.com` 原子替换，否则删除目标后重命名 | 同流程；重命名走 RNFR/RNTO（串行） | 同 FTP | 本地重命名（同盘原子） |
| 符号链接 | 读链接目标并在目标侧创建链接（复制链接本身） | 不支持，跳过并记录 | 同 FTP | 支持 |
| 读写流 | SFTP 流式读写 + 句柄调度 | 队列化 PUT/GET，出错 `ABOR` | 同 FTP | 本地流 |
| 典型失败 | 句柄耗尽、算法不匹配、跳板/私钥读取失败 | 550/权限错误、LIST 解析差异、数据连接 NAT 问题 | 证书不受信、TLS 版本/模式不匹配 | 权限/路径错误 |

**关键结论**：协议差异集中在 `RemoteBackend` 实现内；同步/传输/UI 只依赖统一抽象。FTP 的串行与时间精度、FTPS 的 TLS 模式、SFTP 的句柄上限和跳板私钥读取是容易漏掉的约束，已写入规格与任务。

## Decisions

### 1. 使用 Rust 代码插件 + `winc-plugin` crate
**选择**：`type: "code"` 的 Rust 原生可执行程序，使用官方 `winc-plugin` crate 的 `serve()` 与 `Handler`。
**理由**：代码插件是唯一能维持连接、执行传输、渲染交互页面的类型；官方代码插件均为 Rust，crate 已封装 JSON-RPC 分帧、取消、回复上限、页面视图请求与错误码；Rust 便于产出 6 平台单文件二进制，无 Python 运行时依赖。
**备选**：Python 代码插件——本地开发可行，但发布要求 `main.binaries` 预编译产物；声明式插件无法维护连接与 UI，直接排除。

### 2. 配置与运行时状态
**选择**：主配置 `.winc/sftp.json`，兼容只读 `.vscode/sftp.json`；支持单个配置对象或配置数组，数组每个条目是一个独立配置（`context` 决定其本地目录），字段直接解析，无 profile 层。`profiles` 与 `defaultProfile` 彻底移除，旧配置中的这两个字段按未知字段忽略。`remotePath` 规范化；`privateKeyPath`/`ignoreFile` 相对工作区解析；`agent` 的 `$VAR` 展开。运行时状态（活动配置项索引、自动上传开关）写用户本地数据目录中按工作区标识隔离的文件，不写入项目；View Content 下载到系统缓存目录临时文件并以 `readOnly: true` 打开（不写入工作区；打开时清理超过 24 小时的旧缓存），Edit in Local 下载到本地映射路径。
**理由**：Winc 插件 `settings` 是扁平 key-value 加固定声明，无法表达嵌套配置；状态写项目会污染源码树且需要用户配置 gitignore，本地数据目录更干净；移除 profile 后每个配置数组条目即独立连接，语义与右键路径解析一致。
**备选**：`.winc/sftp-state.json`——会在未提交状态下改动工作区，否决。

### 3. 轻量激活（方案 A）
**选择**：清单不声明 `main.documents`；插件进程仅由页面打开、动作/菜单/按钮/命令触发启动；当前项目存在配置且首次使用后，通过 `winc/watchFiles` 订阅（含哨兵模式 `.winc/.sftp-keepalive`）与常驻状态栏工作状态指示器驻留，保持本窗口内保存自动上传与 `winc/filesChanged` 监听；无配置项目不显示状态栏与任何常驻界面元素，动作结束即不再驻留。
**理由**：`main` 没有 `when.projectFiles` 条件；声明 `documents:["*"]` 会让插件在任何项目的任意文本文件上启动进程，违背轻量原则。Winc 源码确认文件订阅与状态栏项可保持进程驻留；状态栏显示“空闲/上传中/下载中/同步中/删除中”反映工作状态，不显示配置/连接信息。
**代价**：上传自动保存与 watcher 需在项目内首次使用 SFTP 后才生效（配置缓存只在首次/配置变化时读取，避免反复 `winc/readFile` 失败日志）；`watcher` 仅在 Winc 实际监视的目录范围生效。

### 4. 协议后端抽象
**选择**：`RemoteBackend` trait 覆盖：`connect`、`list`、`lstat`、`get`/流式读取、`put`/流式写入、`open`/`close`/`fstat`（需要句柄的协议）、`rename`、`rename_atomic`、`remove`、`mkdir`/`ensure_dir`、`chmod`、`futimes`、`readlink`/`symlink`、`open_terminal_args`。实现：
- `SftpBackend`：`russh` + `russh-sftp`；支持 agent、keyboard-interactive、algorithms、hop（direct-tcpip 通道）、`limitOpenFilesOnRemote` 句柄队列。
- `FtpBackend`：`suppaftp`（含 FTPS/TLS 与被动模式）；所有控制通道命令经单队列（`concurrency` 强制为 1），实现 `SITE CHMOD`、`MFMT` 探测与降级。
- `LocalBackend`：兼容 `protocol:"local"`，用 `std::fs` 实现同一 trait，同时可作为同步/传输测试的假目标。
**理由**：协议差异收敛在后端；纯 Rust 依赖避免 libssh2 等 C 库的交叉编译问题。

### 5. 远程浏览器使用 Winc 原生 `tree` 节点 + 底部选中项操作栏
**选择**：远程浏览器页面用 Winc 原生 `tree` 节点（rev 44+，本机 rev 47 支持）渲染目录树，保证同级文本/复选框无需求下的天然对齐与层级缩进，支持选中与键盘上下/左右导航；`box` 作为整页 `drop` 容器，拖入文件上传到当前选中的文件夹或远程根目录；底部根据选中项显示下载/打开/对比/删除（文件夹另有上传到此）；大目录通过树中「显示更多」节点分页，未加载目录展开时显示加载中占位。双击文件在 600ms 内检测并打开；删除/打开采用页面内联确认。
**理由**：此前自定义 `box` 行在 Winc 横排布局中无法给文字/占位盒/悬停操作盒固定宽度，多个无固定宽度子节点会平分宽度并在窄侧栏换行，导致文件与文件夹错位、行高异常；原生 `tree` 由 Winc 统一布局，交互与对齐稳定。`tree` 节点不支持每行按钮/复选框/右键菜单，因此用底部操作栏替代多选/悬停行内操作，端口/打开等仍保留命令入口。源码确认单次页面渲染有节点上限，需懒加载与分页。

### 6. 命令、菜单、入口、设置与状态展示
**选择**：移除 profile 概念与侧栏图标按钮，按“是否需要指定具体配置”划分菜单：
- `pages`：`remote`（`SFTP：远程浏览器`，通过 `winc/showPage` 打开的普通标签页）、`actions`（SFTP 命令页，保留上下文无关的全局/活动文件动作）、`log`（SFTP 输出）。
- `menus`（全部带 `when.projectFiles: [".winc/sftp.json", ".vscode/sftp.json"]`）：
  - 文件：上传、下载、强制上传、强制下载、与远程对比（按文件所属配置解析）。
  - 文件夹：上传、下载、同步，以及 `SFTP：远程浏览器`、`SFTP：上传变更文件`、`SFTP：打开 SSH 终端`、`SFTP：测试连接`（按右键路径所属配置解析；非 SFTP 配置打开 SSH 终端弹出明确错误）。
  - 项目（全局/遍历）：`SFTP：编辑配置`、上传/下载整个项目、`SFTP：上传变更文件`（遍历所有配置，每个配置只检查本地 `context` 目录内的 Git 变更）、三种同步（遍历所有配置）、取消所有传输。
  - `SFTP: Set Profile` 及相关 profile 菜单彻底移除。
- `buttons`：不声明任何侧栏按钮/图标；`keybindings` 不声明（Winc 代码插件键位只能显示未翻译动作 ID）；不声明标题栏按钮。
- `settings`：`debug`、`printDebugLog`、`downloadWhenOpenInRemoteExplorer`（默认 `true`，View Content 只读查看）。
- `permissions`（最小权限）：`file` `scope: "all"`；插件自身 `.winc-bin/winc-sftp` 与 `.exe` 进程权限；`git` 进程权限（用于读取 `git status` 变更）；`ssh` 进程权限供 `winc/openTerminal`。不申请 `terminals`。
- 远程浏览器：多配置数组时顶部仅保留配置项下拉（显式选择当前查看的配置，无 Profile）；从具体配置文件夹菜单打开时设置活动配置项并通过 `winc/showPage` 聚焦页面；manifest `winc` 最低版本提升为 `>=0.4.1-nightly.4`（capabilities revision 48 才有 `showPage`），不做旧版降级。
- 状态栏：配置项目驻留时始终显示工作状态（空闲/上传中/下载中/同步中/删除中，按界面语言本地化），点击通过 `winc/showPage` 打开远程浏览器；无配置项目移除状态栏项。
- 反馈：`winc/notify` 使用简短本地化「标题：描述」，不重复 Winc 自动添加的 `SFTP：` 前缀；完整技术错误与调试细节写入「SFTP 输出」。未命中 context 的路径按方案 A 只显示短轻提示，技术细节仅写调试日志。
- 对话框：`SFTP: Edit Configuration` 创建/打开 `.winc/sftp.json`；密码/口令与键盘交互用 `winc/showInput` 且标题本地化；无 Set Profile 对话框。

### 7. 传输引擎语义
**选择**：传输任务队列支持并发上限、取消令牌（接 `$/cancelRequest` 与「取消全部传输」，中止流/FTP ABOR）、进度事件；上传优先使用 `winc/readFile` 的 `unsaved:true` 读取编辑缓冲区，避免强制保存；`useTempFile` 写 `<目标>.new` 再重命名；SFTP 保留目标模式与时间戳，FTP 尽力 `SITE CHMOD`/`MFMT` 并记录降级；符号链接复制链接本身（FTP 跳过）；同步按秒级 mtime+大小比较并实现全部 `syncOption` 语义；watcher 约 550ms 防抖并跳过正在由插件下载写入的路径以避免回环；下载覆盖未保存文档前提示或跳过；失败清理临时文件且保留原文件。
**理由**：对齐原插件行为，同时修复原实现中易造成数据丢失或回环的问题；取消与并发是核心体验。

### 8. 工作区文件访问走 Winc 文件 API
**选择**：配置与工作区文件的读取/写入统一走 `winc/readFile`（含 `unsaved:true`、分块/range）与 `winc/writeFile`，文件位置使用 Winc 的 `{path, remote}` 引用；工作区根来自 `winc/initialize` / `winc/workspaceChanged`。**仅支持本地工作区**：`workspace.remote` 非空时不加载配置与监听、隐藏状态栏、拒绝所有动作，页面显示本地工作区提示。
**理由**：插件进程始终在本机运行，目录同步/监听/本地 Git 路径映射依赖本机工作区文件系统；Winc 插件协议未提供远程工作区目录列举/创建/元数据接口（已提交 Winc issue #3514 请求插件清单级启用条件）。走 Winc 文件 API 可遵守权限模型并统一读写；插件自身的 SFTP/FTP 目标连接仍由插件直接发起网络连接。

### 9. 测试、构建与多插件发布
**选择**：
- 单元测试：配置解析/默认值/多配置与旧 profile 字段忽略、路径规则、ignore 匹配、sync 差异与 `syncOption`、协议降级、文件名与路径安全校验。
- 集成测试（Python）：Mock Winc JSON-RPC 宿主（含 revision 48 与 `winc/showPage`）+ 本地 Paramiko SFTP 服务 + pyftpdlib FTP/FTPS（明文、显式、仅控制通道）与自签名证书；覆盖连接测试、未保存缓冲区上传、保存自动上传、下载、忽略规则、watcher 注册与上传/删除、私钥认证、原生树选择、底部操作栏、删除内联确认与列表刷新、同步+删除确认、Git 变更上传（项目级遍历与单配置 scope）、拖拽上传、命令页、配置打开、状态栏打开远程浏览器、日志页调试传输记录、远程打开回写、Diff、context 根目录映射、多配置动作（远程浏览器目标配置、SSH 终端 SFTP-only 错误）、Winc SSH 远程工作区禁用（状态栏隐藏、动作拒绝、页面本地化提示）与方案 A 未命中提示。
- 词条检查：`scripts/check-locales.py` 校验 en-US/zh-CN key 一致、非空、无未翻译项与源码/manifest 引用完整，并作为 CI 步骤。
- 发布仓库布局：按 Winc Registry 规范将插件置于 `plugins/sftp/`；根目录 README 说明仓库与插件；插件目录自身包含 README（含数据访问说明）、中英 README、LICENSE、CHANGELOG、locales、icons。
- 多插件版本管理：每个插件独立 `plugin.json` 版本、独立 tag `<目录名>-v<版本>`（本插件 `sftp-v0.1.0`）、独立工作流 `.github/workflows/sftp.yml`（`master` 只监听 `plugins/sftp/plugin.json`，PR 监听插件目录/相关 CI 文件）和独立 Registry 注册文件；以后新增插件复制工作流并改 tag/path 即可。
- GitHub Actions：`master` 的 push 只在 `plugins/sftp/plugin.json` 变化（版本/发版）时触发全量流程，普通源码/文档 push 不触发 6 平台构建；PR 改动 `plugins/sftp/**` 或相关 CI 脚本/工作流时运行词条检查、`cargo test --locked`、release 构建、`winc plugin check`（不发布）；也可 `workflow_dispatch` 手动触发；矩阵在原生 runner 构建 Linux/Windows × x64/arm64 四个目标，macOS x64/arm64 合并到一个 `macos-latest` Apple Silicon job 顺序交叉编译（Xcode SDK 支持 arm64→x86_64，避免占用两个稀缺 ARM64 runner 名额），六个 ZIP 的根目录直接放 `winc-sftp[.exe]` 并保留 Unix 可执行位。发版不再由手动 tag 触发：`plugin.json` 变化的 `master` push（或 manual dispatch）在 `release` job 中由 `plugin.json` 的 `version` 推导 `sftp-v<version>`；若 tag 尚不存在，则运行 `scripts/update-binaries.py` 计算 `sha256`/`size` 写入 `main.binaries`，生成带 `[skip ci]` 的自动提交并推回 `master`，再在该自动提交（`--target`）上创建 tag 与 GitHub Release 并上传 6 个 ZIP；若 tag 已存在则跳过并提示升版本。因此 tag 始终指向包含 `main.binaries` 的自动提交，也是 Registry 注册使用的提交。全程使用内置 `github.token`（需开启 Actions Write 权限，不需要 PAT），工作流保留详细注释作为后续插件复制模板。
- Winc Registry：`release` 成功后由 `registry-pr` job 使用 Repository secret `GHP_TOKEN`（跨仓库 PAT；不能使用只作用于当前仓库的 `github.token`）运行 `.github/scripts/publish-registry-pr.py`：自动 fork/同步 `DEEIX-AI/winc-registry`，在分支 `plugin/<plugin id>` 上生成/更新 `plugins/liux.sftp.toml`（固定 `repository = "lx0758/Winc-Plugins"`、`owner_id`、`repository_id`、`path`、`version`、`commit` 与作者），推送前先检查上游注册文件：上游已收录相同 `version`+`commit` 则跳过；同 `version` 但 `commit` 不同则报错要求升版本；同时检查打开中的 PR，若其他分支已修改同一注册文件则报错避免重复，若同分支已存在打开 PR 则原地更新标题/正文，否则创建新 PR。即使 tag 已存在（release 跳过发布），`workflow_dispatch`（或包含 `plugin.json` 变化的 push）也会运行该 job 以补齐/更新 PR（注册已与上游一致时脚本直接跳过）；脚本创建 fork 使用 `gh repo fork <repo> --clone=false`（带仓库参数时不能传 `--remote`）。社区代码插件要求构建记录链接（自动 PR 正文包含 Release 与 Actions run 链接），且仅在 Winc > 0.4.0 的市场显示。

### 10. 本地化、错误提示与调试日志
**选择**：
- 所有面向用户的字符串（通知、错误分类、对话框标题、状态栏、页面按钮/tooltip、同步删除确认项、Diff 标题与左右栏标题、未就绪提示等）统一从 `locales/en-US.json` / `locales/zh-CN.json` 读取，中英文 key 集合一致且中文项不得保留英文；`check-locales.py` 在 CI 中强制校验。
- `AppState::user_error` 将常见技术错误映射为可理解的本地化类别（未找到配置、缺少/取消凭据、私钥不可读、超时、无法连接、认证失败、权限不足、协议不支持符号链接等），未知错误统一“操作失败，详情见 SFTP 输出”；`notify_failure` 始终把完整技术细节写入「SFTP 输出」，通知只显示简短本地化标题+描述。
- 未命中 context 的路径（方案 A）：动作仍可从菜单触发，但只发一条非错误轻提示（“无法操作：所选路径不在已配置的 context 范围内” / “Cannot run: selected path is outside the configured contexts”），完整 `no configuration context matches ...` 仅写调试日志，不再打印 `[sftp][error]` 到 stderr。
- 调试日志：`state.log` 只写内存日志页，不再默认 `eprintln!`；`debug_log` 仅在插件设置 `debug` 或 `printDebugLog` 开启时记录，开启 `printDebugLog` 时同时输出 `[sftp][debug]` 到进程 stderr/插件运行记录。开启调试日志后，上传、下载、Edit in Local 回写、目录列表、远程创建/删除、同步计划与结果、符号链接等传输记录全部入调试日志。
- 传输日志中的本地路径统一使用工作区相对路径（多配置时包含 context 目录前缀，如 `0.debian/config.sh`），远程路径使用绝对路径；例如 `uploaded 0.debian/config.sh -> /home/liux/server/config.sh (271 bytes)`、`downloaded /home/liux/server/config.sh -> 0.debian/config.sh (271 bytes)`；凭据永不写入日志。

## Risks / Trade-offs

- [方案 A 下保存自动上传在首次使用前不生效] → 在已配置项目中首次使用后通过 `winc/watchFiles` 订阅（含哨兵模式 `.winc/.sftp-keepalive`）与常驻状态栏工作指示器驻留，并提供显式「启用/停用自动上传」开关与文档说明；这是实现轻量的既定代价。
- [Winc 文件监听范围受工作区监视限制] → 文档说明 `watcher` 仅对 Winc 监视目录生效；用户可依赖 `uploadOnSave` 与手动上传；无法监听工作区外目录。
- [页面节点与控件上限 4096，大目录/深目录可能截断] → 目录懒加载 + 分页/「显示更多」，并在截断时提示。
- [无逐行右键菜单、原生树不支持逐行按钮/复选框] → 原生树保证对齐与键盘导航，选中项动作放入底部操作栏；本地文件树多选上传通过 `context.paths` 保留。
- [FTP 时间精度低、LIST 格式因服务器而异、MFMT/SITE CHMOD 不一定支持] → 提供 `remoteTimeOffsetInHours`；识别不可解析项跳过；降级并记录；集成测试覆盖多种服务器实现。
- [FTPS 的 `secureOptions` 与 Node TLS 选项不完全一一对应] → 优先映射常用项（`rejectUnauthorized`、CA 证书等），未识别项记录警告；文档说明差异。
- [SFTP 句柄耗尽与跳板私钥位置差异] → 句柄队列 + `limitOpenFilesOnRemote`；跳板每跳私钥在上一跳文件系统读取并单元/集成测试覆盖。
- [SSH/FTP 库跨平台交叉编译与 TLS 后端差异] → 倾向纯 Rust 依赖，M0 先做 6 平台构建验证；TLS 行为在集成测试覆盖。
- [Winc 协议 revision 演进/版本差异] → 清单要求 `winc: ">=0.4.1-nightly.4"`（capabilities revision 48 提供 `winc/showPage`），在 `winc/initialize` 检查 `capabilities.revision` 与所需请求；`winc/showPage` 用于从配置文件夹菜单打开远程浏览器，不做旧版降级；`winc/openFile` 以 notification 方式发送（Winc 0.4.0 不接受带 id 的请求）。
- [进程 5 分钟空闲退出导致连接/监听状态丢失] → 驻留时保持状态栏项；连接按需重建；必要状态写入本地数据目录。
- [密码仅会话保存] → 用户每次新会话需重新输入；后续可评估声明式 secret 设置作为可选持久化。

## Migration Plan

- 全新插件，无既有数据迁移。
- 用户可从 `.vscode/sftp.json` 直接复用配置，或执行 `SFTP: Edit Configuration` 生成 `.winc/sftp.json`。
- 回退：在 Winc 中禁用/卸载插件或移除开发插件即可，不改动用户的 `sftp.json`；用户本地数据目录中的状态文件可安全删除。

## Implementation Notes (0.1.0)

- **选型已定**：SFTP 使用 `russh` 0.67 + `russh-sftp` 4.0（`ring` 后端 + AES/ECDH/ML-KEM 等算法特性），FTP/FTPS 使用 `suppaftp` 13.1（`rustls-ring`、`deprecated` 特性启用隐式 FTPS），并以 vendored 方式打了小补丁新增 `into_secure_control_only` 以支持 `secure: "control"`；TLS 证书校验支持 `rejectUnauthorized` 与自定义 CA。
- **仅本地工作区限制**：Winc 插件协议没有根级/`main` 的 `when.remote` 能力，已在 Winc 提交 issue #3514 请求清单级启用条件；在通过前不声明菜单 `when.remote: false`，而是在 `reload_workspace_config` / `update_status` / `run_action` / 页面渲染与事件处理 / `documentSaved` / `filesChanged` 中统一检查 `workspace` 是否为 `WsPath::Remote`：远程工作区不加载配置、不注册 watcher、隐藏状态栏并拒绝动作；页面仅显示本地工作区提示。待 #3514 通过后再独立加入清单级限制。
- **View Content 清理限制**：Winc 没有普通文件标签关闭通知（只有插件页 `winc/pageClosed` 与 `main.documents` 订阅文档的 `winc/documentClosed`），因此无法在关闭标签时立即删除临时文件；采用系统缓存目录 + 同路径覆盖 + 打开时清理超过 24 小时旧缓存的折中方案。
- **Winc 页面 `when` 与 `showPage`**：Winc 0.4.0 / 0.4.1-nightly.3 的页面解析不支持 `when.projectFiles` 且没有 `winc/showPage`。实现改为：远程浏览器是普通标签页、无侧栏图标按钮，由配置文件夹右键菜单 `SFTP：远程浏览器` 触发 `main:liux.sftp.open-remote-explorer`，解析路径所属配置后调用 `winc/showPage` 打开并定位；清单最低版本提升为 `winc: ">=0.4.1-nightly.4"`，不提供旧版降级。`winc plugin check`（0.4.1-nightly.4）0 errors / 0 warnings。
- **交互对话框约束**：Winc 的 `showInput`/`showPick`/`chooseFile`/`openFile`/`showDiff`/`openTerminal`/`showPage` 仅在一次用户操作后 5 秒内可用且消耗该次交互；实现中每动作最多使用一次对话框，远程浏览器与同步删除确认改用页面内联确认，后台自动上传/监听不弹窗；`winc/openFile` 作为 notification 发送；`winc/showPage` 仅在能力列表存在时调用。
- **远程浏览器实现**：最终采用 Winc 原生 `tree` 节点（对齐、目录缩进、键盘导航），头部仅提供多配置时的配置项下拉选择（无 Profile）与刷新/上传/新建文件/新建文件夹按钮；树中 `显示更多` 节点负责分页；选中项底部操作栏提供下载/打开/对比/删除（文件夹为上传到此）；双击文件 600ms 内触发打开流程；拖拽到页面时上传到当前选中的文件夹（否则远程根目录）；不使用复选框批量操作与标题栏上传/下载按钮；不声明键位映射。
- **本地化与日志**：所有用户可见文案来自 en-US/zh-CN 词条；通知为本地化「标题：描述」，技术细节写「SFTP 输出」；context 未命中按方案 A 短提示；传输调试日志包含单文件/同步/列表/创建删除等记录，本地路径为工作区相对路径（含 context 前缀），远程为绝对路径；仅 `printDebugLog` 开启时写 stderr。
- **验证结果**：`cargo test` 15 项单元测试通过（含旧 profile 字段被忽略的测试）；`tests/integration_test.py` 使用 Mock Winc JSON-RPC 宿主、Paramiko SFTP 服务与 pyftpdlib FTP/FTPS 服务验证了 test connection、未保存缓冲区上传、保存自动上传、下载、忽略规则、watcher 注册与上传/删除、私钥认证、原生树渲染/选择、删除内联确认、同步+删除确认、Git 变更上传、拖拽上传、命令页、配置打开、状态栏提示、日志页含调试传输记录、远程文件只读缓存打开与回写、Diff、明文 FTP、显式 FTPS、控制通道 FTPS（隐式 FTPS 已实现但未在本地测试服务上实测）、context 根目录映射与未命中提示（全部通过）；`scripts/check-locales.py` 通过（80 个词条中英文一致）；`winc plugin check`（v0.4.1-nightly.4）0 errors / 0 warnings；新增多配置测试覆盖项目级/单配置 Git 变更上传、配置文件夹打开远程浏览器与 SSH 终端、非 SFTP 配置错误提示、旧 profile 字段忽略；`winc plugin check` 0 errors / 0 warnings。
- **0.1.0 尚未覆盖/差异**：已彻底移除 `profiles`/`defaultProfile`/`SFTP: Set Profile`（旧字段忽略），目录浏览由远程浏览器与测试连接覆盖，不提供独立列出目录命令；不支持 Winc SSH 远程工作区（仅支持本地工作区）；FTP 符号链接跳过、`SITE CHMOD`/`MFMT` 降级；`remote` 引用不支持；`downloadOnOpen` 在远程浏览器以 Edit in Local / View Content / Confirm 近似实现；本地已能构建 Linux/Windows x64，macOS 与 arm64 产物依赖 GitHub Actions 原生 runner；`SFTP：打开 SSH 终端` 需要 Winc 终端模块开启。
- **发布状态**：插件按 Winc Registry 规范位于 `plugins/sftp/`，根目录 README 与插件数据访问说明、`scripts/update-binaries.py`、`scripts/check-locales.py`、`.github/scripts/publish-registry-pr.py`、`.github/workflows/sftp.yml`（6 平台、单个 macOS runner 双架构交叉编译、Release + `main.binaries` 回写、自动 Registry PR，并带后续插件参考注释）均已就绪；`sftp-v0.1.0` Release 已发布（6 个 ZIP 与 `main.binaries` 已生成）。工作流为 `master` push（`plugin.json` 变化）自动回写 `main.binaries`、在该提交上自动打 tag/创建 Release，并自动创建/更新 Winc Registry PR；本次菜单/Profile 重构后需提升版本重新发版并更新 Registry PR（社区代码插件仅显示于 Winc > 0.4.0 市场）。
