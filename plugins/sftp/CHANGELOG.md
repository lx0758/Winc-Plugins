# Changelog

## 0.1.1 — 2027-01-01

安全与数据完整性修复（回应 Winc Registry 审核）：

### Security

- SFTP 连接现在用 `~/.ssh/known_hosts` 校验服务器主机密钥（含每一跳代理）；未知密钥会弹窗显示 SHA-256 指纹并询问，只有用户确认后才写入 `known_hosts`；已记录密钥发生变化时拒绝连接。
- 远程服务器返回的文件名会经过路径安全校验（拒绝 `..`、路径分隔符与空名），下载、同步、远程浏览器与缓存路径不会再逃出工作区。
- `sshCustomParams` 与 `host` 在打开 SSH 终端前经过白名单/黑名单校验，拒绝 `ProxyCommand`、`LocalCommand`、`RemoteCommand`、`KnownHostsCommand`、`Include`、`PKCS#11Provider`、`-F`/`-E`/`-S`/`-O` 等可执行本地命令或加载配置/库的选项。

### Fixed

- 上传全部、同步与监听始终排除 `.git`、`.winc/sftp.json` 与 `.vscode/sftp.json`，避免把配置中的密码上传到远程。
- 同步规划时远程目录列举失败不再当作空目录并删除本地文件；连接、权限等错误会中止同步（仅明确的目录不存在视为空）。
- 编辑配置时不再用模板覆盖 JSON 写错的已有配置，而是打开原文件；远程新建文件/文件夹遇到同名目标会先确认（默认取消，不再静默清空已有文件）。
- 编辑器打开的文件只有在磁盘内容为合法 UTF-8 文本时才使用未保存缓冲区；GBK、UTF-16 等非 UTF-8 文件直接上传原始字节，不再被转成 UTF-8 破坏编码。
- FTP/FTPS 控制连接被服务器关闭后，下一条命令会自动重连并重试一次。
- 多配置时远程浏览器的上传、拖拽上传与新建文件使用当前选中的配置，而不是第一个配置。

### Changed

- 同步前对远程目录项做安全名校验，删除远端目录时也不再把列举失败当作空目录。
- 文档文案与测试覆盖：known_hosts 校验、路径穿越、SSH 参数注入、受保护路径排除、同步列举失败、覆盖确认、GBK/UTF-16 上传、FTP 重连、多配置远程浏览器与配置损坏保留。

## 0.1.0 — 2026-12-30

首个可用版本。

### Added

- Winc 代码插件（`liux.sftp`），支持 SFTP、FTP、FTPS（显式 / 仅控制通道 / 隐式）以及兼容的 `local` 协议。
- 配置：`.winc/sftp.json` 为主、只读兼容 `.vscode/sftp.json`；支持 VS Code 兼容字段、多配置数组与 `context`、忽略规则、`watcher`、`syncOption`、连接/认证相关字段。
- SFTP 后端（russh + russh-sftp）：密码 / 私钥 / 口令 / ssh-agent / keyboard-interactive、`algorithms`、`limitOpenFilesOnRemote`、多级 `hop` 跳板、`~/.ssh/config`、保活与超时。
- FTP/FTPS 后端（suppaftp + rustls，vendored 补丁支持 `secure: "control"`）：被动/主动模式、`SITE CHMOD`、`MFMT` 降级、符号链接跳过。
- 传输：上传/下载当前文件、当前文件夹、整个项目、右键文件/文件夹、Force 变体、保存自动上传（优先读取未保存缓冲区）、watcher 自动上传/删除、Git 变更上传、临时文件/原子写入、权限位/时间戳/符号链接、忽略规则、并发、取消与进度。
- 同步：本地→远程、远程→本地、双向；mtime+size 比较、`remoteTimeOffsetInHours`、`delete`（确认）、`skipCreate`、`ignoreExisting`、`update`。
- 远程浏览器：按需打开的页面、多配置切换、原生树形列表（对齐的层级缩进、文件夹图标、键盘导航）、目录懒加载与分页、选中项底部操作栏、双击打开、拖拽上传、与本地 Diff、打开远程文件（Edit in Local / 只读缓存 View Content）、刷新、新建文件/文件夹、内联确认。
- SFTP 命令页、项目菜单、配置门控的侧栏按钮、工具栏按钮与快捷键。
- 状态栏作为工作状态指示器常驻（空闲 / 上传中 / 下载中 / 同步中 / 删除中）；已配置项目的进程驻留通过内部 `winc/watchFiles` 订阅维持。
- 日志页（SFTP 输出）、`debug` / `printDebugLog` / `downloadWhenOpenInRemoteExplorer` 设置、中英文文案。
- 端到端测试（Mock Winc JSON-RPC 宿主 + Paramiko SFTP + pyftpdlib FTP/FTPS）、Makefile（`make` / `make windows` / `make linux` 等）、Windows 交叉构建脚本、GitHub Actions 构建矩阵。

### Fixed during initial development

- `winc/openFile` 按协议以通知发送（不再被 Winc 0.4.0 当作未知请求拒绝）。
- 配置读取缓存，避免只有一个配置文件路径时反复产生 `winc/readFile` 失败日志。
- `winc/showPage` 仅在 Winc 声明支持时调用，0.4.0 上降级为提示。
- 上传本身是 context 根的文件夹时，把其内容映射到 `remotePath`，不再生成同名远程子目录。
- 远程文件缓存按连接身份生成路径，多个配置共享同一 `remotePath` 时不冲突。
- 远程浏览器顶部移除重复名称标签；树形按层级缩进。
- 忽略非法 `watcher.files` 模式并去重 watcher 模式。
- 开启「调试日志」后，上传/下载/删除/创建/目录列出与同步计划/结果等传输记录写入「SFTP 输出」调试日志（开启「输出调试信息」时同时写入 Winc 插件运行记录）。
- 错误/成功提示统一为简短本地化“标题：描述”文案（Winc 会自动加 `SFTP：` 前缀，插件消息不再自带 SFTP 前缀）；未命中 context 仅提示“无法操作：所选路径不在已配置的 context 范围内”，完整技术细节写入「SFTP 输出」/错误日志；对话框标题、传输通知、状态栏工作标签按中英文界面本地化。
- 远程浏览器改用 Winc 原生 `tree` 节点渲染目录树（彻底解决自定义行在窄侧栏下的换行与错位），操作按钮移至底部选中项操作栏。
- 移除会显示未翻译动作 ID 的插件快捷键声明（上传 Git 变更仍可在项目菜单与 SFTP 命令页使用）。
- 移除标题栏（最小化按钮旁）的上传/下载按钮。
- 发布流程：GitHub Actions 构建 6 个平台 ZIP 并发布 Release，发版时自动回写 `plugin.json` 的 `main.binaries`（平台下载地址、SHA-256、大小）。
- 补全本地化：同步删除确认项计数、Diff 标题、Winc 未就绪提示等不再硬编码英文；清理已废弃的界面词条。
- 按 Winc Registry 规范将插件目录迁移到 `plugins/sftp/`；Release tag 使用插件命名空间 `sftp-v<version>`，便于仓库后续管理多个独立版本插件。
- 彻底移除 Profile 概念（`profiles`/`defaultProfile`/`SFTP: Set Profile`/profile 下拉与状态；旧配置字段按未知字段忽略）；远程浏览器顶部仅保留多配置时的配置项下拉。
- 移除侧栏“SFTP：配置”“打开远程浏览器”两个图标按钮；菜单按“是否需要指定配置”重排：项目菜单保留全局/遍历动作（配置、上传/下载整个项目、`SFTP：上传变更文件`、三种同步、取消所有传输）；配置文件夹菜单提供 `SFTP：远程浏览器`、`SFTP：上传变更文件`、`SFTP：打开 SSH 终端`、`SFTP：测试连接` 及文件夹上传/下载/同步；文件菜单保留上传/下载/强制/对比。
- `SFTP：上传变更文件` 项目级遍历所有配置且每个配置只用 `git status -- ...` 检查其本地 `context` 目录；配置文件夹菜单仅处理该配置；`SFTP：打开 SSH 终端` 对非 SFTP 配置弹出明确错误。
- 限制插件仅在本地工作区使用：远程工作区不加载配置、不注册监听、不显示状态栏并拒绝动作；页面提示仅支持本地工作区（清单级限制待 Winc issue #3514 通过后独立加入）。
- 远程浏览器操作反馈：删除/下载/打开/对比/上传/新建期间显示进行中指示并禁用相关按钮；删除完成后立即从列表移除失效项并刷新所在目录。
- 「上传变更文件」改为在本机工作区直接调用 `git`（不再经 `winc/run` 触发权限拒绝），并支持工作区为 Git 仓库子目录时剥离仓库前缀；`git rev-parse` 仅在 context 为工作区根时按需调用。
- `downloadWhenOpenInRemoteExplorer`（默认只读查看内容）默认值改为开启；View Content 下载到系统缓存目录的临时文件并以 `readOnly: true` 打开，不写入工作区；Edit in Local 仍下载到映射路径并在保存时回写；打开新只读文件时会清理超过 24 小时的旧缓存。
- 最低 Winc 版本提升为 `>=0.4.1-nightly.4`（capabilities revision 48），通过 `winc/showPage` 从配置文件夹菜单直接打开并定位远程浏览器；远程浏览器页面标题/菜单改为 `SFTP：远程浏览器`。
