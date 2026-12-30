# Proposal

## Why

Winc 目前没有内置的 SFTP/FTP 文件同步能力，而大量 Web/服务端开发者习惯使用 VS Code 的 `Natizyskunk.sftp` 插件完成「本地编辑、保存即上传、远程浏览与目录同步」。借助 Winc 0.4.0 的代码插件机制，可以把这个工作流带到 Winc：以 Rust 编写独立进程，通过 JSON-RPC 与 Winc 交互，同时保持 Winc 一贯的轻量理念——未配置 SFTP 的项目不显示任何界面，不常驻后台。

## What Changes

- 新增一个 Winc 代码插件（`type: code`，Rust + `winc-plugin` crate），提供 SFTP、FTP、FTPS 上传、下载、目录同步与保存自动上传能力。
- 配置文件使用项目内 `.winc/sftp.json`，字段与结构兼容 VS Code `sftp.json`（单配置对象、多配置数组、`context`、`ignore`、`watcher`、`syncOption`、`hop`、`secure`/`secureOptions`/`passive` 等；彻底移除 `profiles`/`defaultProfile`，旧字段按未知字段忽略）；同时兼容读取已有的 `.vscode/sftp.json`。FTPS 按原插件语义通过 `protocol:"ftp"` + `secure`（`true`/`"control"`/`"implicit"`）启用，并兼容 `protocol:"ftps"` 别名与 `protocol:"local"`。
- 明确三种协议及本地后端的差异语义：默认端口、FTPS 加密模式与证书选项、被动模式、SFTP 保活/算法/打开文件句柄上限、跳板连接（每跳私钥从上一跳文件系统读取）、FTP 控制通道串行、SFTP 模式/时间戳保留与 OpenSSH 原子上传、FTP `SITE CHMOD`/`MFMT` 降级、符号链接支持差异。
- 新增按需打开的「SFTP：远程浏览器」页面：页面为普通标签页，不再提供侧栏图标按钮；在具体配置对应的文件夹右键菜单选择 `SFTP：远程浏览器`，插件通过 `winc/showPage`（要求 Winc >=0.4.1-nightly.4 / revision 48）打开并定位到该配置；使用 Winc 原生 `tree` 节点展示目录树，提供目录懒加载、分页、选中项底部操作栏、双击打开、拖拽上传、与本地 Diff、删除确认与新建文件/文件夹；多配置时顶部仅保留配置选择下拉，不提供 Profile。
- 采用方案 A 的轻量激活策略：不声明 `main.documents`，插件进程只在用户于当前项目实际使用 SFTP 时启动；配置项目通过 `winc/watchFiles` 订阅（含哨兵 `.winc/.sftp-keepalive`）与常驻状态栏工作状态指示器（空闲/上传中/下载中/同步中/删除中）保持驻留，从而启用保存自动上传与文件监听；无配置项目不显示状态栏或入口。
- 提供文件/文件夹/项目右键菜单、SFTP 命令页与命令面板入口，覆盖原插件主要已实现命令：上传/下载当前文件、文件夹、整个项目、Force 变体、上传变更文件、三种同步、删除远程、创建文件/文件夹、Diff、Edit in Local/View Content、刷新、Reveal、取消传输、打开 SSH 终端、配置、测试连接、切换自动上传等。按“是否需要指定具体配置”分层：项目菜单只保留全局/遍历操作（配置、上传/下载整个项目、上传变更文件、三种同步、取消所有传输）；配置文件夹菜单提供 `SFTP：远程浏览器`、`SFTP：上传变更文件`、`SFTP：打开 SSH 终端`、`SFTP：测试连接` 及文件夹上传/下载/同步；文件菜单提供上传/下载/强制/对比。不声明侧栏图标按钮、快捷键与标题栏上传/下载按钮。
- 支持 SFTP/FTP/FTPS 连接与多种认证方式（密码、私钥/口令、ssh-agent、keyboard-interactive、跳板连接），密码通过 `winc/showInput` 按需提示，不落盘。
- 通过 Winc 文件 API 读写工作区文件；**仅支持 Winc 本地工作区**，不支持 Winc SSH 远程工作区（远程工作区下隐藏菜单/状态栏、不加载配置与监听、拒绝动作，页面显示本地工作区提示）；View Content 使用系统缓存目录的临时只读文件（不写入工作区）；运行时状态不污染项目源码。
- 全部面向用户的文案（通知、错误分类、对话框标题、状态栏工作状态、页面按钮/提示）提供中英文词条，并通过 `scripts/check-locales.py` 在 CI 校验词条一致与无遗漏；通知统一为简短本地化「标题：描述」（不重复 Winc 自动添加的插件名前缀），完整技术细节写入「SFTP 输出」；未命中任何 context 的路径只给短提示不报错误日志；开启调试日志后上传/下载/删除/创建/列表/同步计划与结果写入调试日志，本地路径按工作区相对路径显示（包含 `0.debian/` 等 context 目录前缀）。
- 按 Winc Registry 仓库规范将插件放在 `plugins/sftp/`（含 `plugin.json`、README、LICENSE、CHANGELOG、locales、icons、脚本），提供根目录 README 与数据访问说明；采用多插件仓库管理方式（每插件独立版本、独立 `<目录名>-v<版本>` tag、独立工作流与独立 Registry 注册文件），为后续同仓库其他插件预留扩展方式。
- 提供跨平台构建与发布：GitHub Actions 在 Linux/macOS/Windows × x64/arm64 原生 runner 构建 6 个平台 ZIP（ZIP 根目录直接放二进制），推送 `sftp-v<version>` tag 后校验版本、创建 GitHub Release、上传 `sftp-<platform>.zip` 并回写 `plugin.json` 的 `main.binaries`（URL/SHA-256/大小）到 `master`，满足发布到 Winc Registry 的规范。

## Capabilities

### New Capabilities

- `sftp/configuration`: 配置文件发现、VS Code 兼容格式解析、多配置/context（无 Profile 概念）、忽略规则、运行时状态与凭据输入。
- `sftp/connection`: SFTP/FTP/FTPS 连接建立、认证方式、跳板、超时与协议差异、测试连接、状态与错误反馈。
- `sftp/transfer`: 上传/下载、保存自动上传、文件监听、目录同步、上传 Git 变更文件、进度/取消、临时文件与原子上传、权限位。
- `sftp/remote-explorer`: 项目配置门控的按需远程浏览器、原生树与选中项操作栏、双击打开、拖拽上传、Diff、远程文件编辑回写。
- `sftp/runtime`: 按需激活的进程生命周期、watchFiles/状态栏驻留、国际化与错误通知格式、调试日志与传输记录、项目级界面可见性、权限声明与多插件仓库构建发布。

### Modified Capabilities

（无）

## Impact

- 新增插件代码与资源目录 `plugins/sftp/`，包含 `plugin.json`、Rust 源码、`locales/`、`icons/`、`README.md`、`README.zh-CN.md`、`LICENSE`、`CHANGELOG.md` 与发布脚本；仓库根目录提供 README 与 `.github/workflows/sftp.yml`。
- 依赖 Winc 代码插件协议（`winc_plugin` crate，协议版本 1 / capabilities revision 48 所需能力）以及 Rust SSH/SFTP 与 FTP 客户端库。
- 不改动 Winc 本体；发布阶段需要 GitHub Actions 多平台构建，并在 `DEEIX-AI/winc-registry` 提交 `plugins/liux.sftp.toml` 注册文件（固定包含 `main.binaries` 的提交 SHA）。
- 用户需在插件启用时授权文件、进程等权限。
