# sftp/runtime Specification

## Purpose

定义 SFTP 代码插件的轻量激活与进程生命周期、项目级界面可见性、状态栏与本地化通知反馈、调试日志与传输记录、工作区兼容性、权限声明、插件设置以及多插件仓库下的全平台构建发布与 Winc Registry 收录要求。

## Requirements

### Requirement: 轻量按需激活
插件 MUST NOT 在清单中通过 `main.documents` 声明常驻跟踪文档；插件进程 SHALL 仅在用户打开 SFTP 页面或执行 SFTP 动作、菜单、按钮、命令时启动。当前项目无配置时进程在动作结束后 SHALL 可退出且不显示状态栏；当前项目有配置且首次使用后，进程 SHALL 通过 `winc/watchFiles` 订阅（含内部哨兵模式 `.winc/.sftp-keepalive`）与常驻状态栏工作状态指示器保持驻留，从而启用保存自动上传与文件监听。配置读取 SHALL 使用缓存（仅首次、配置文档保存或工作区变化时重读），避免对不存在的 `.winc/sftp.json` 反复发起失败读取。

#### Scenario: 未使用 SFTP 的项目
- **WHEN** 用户打开一个未配置 SFTP 的项目并只编辑文本文件
- **THEN** Winc 不会因本插件启动插件进程，也不显示任何 SFTP 界面或状态栏项

#### Scenario: 首次激活后驻留
- **WHEN** 用户在已配置项目中首次打开 SFTP 页面或执行任意 SFTP 命令
- **THEN** 插件进程启动、显示状态栏工作状态指示器并注册包含 `.winc/.sftp-keepalive` 的 `winc/watchFiles` 订阅，此后本窗口内的保存自动上传与文件监听处于启用状态

#### Scenario: 无配置项目执行命令
- **WHEN** 用户在无配置项目执行 SFTP 命令
- **THEN** 插件给出简短本地化提示且不显示状态栏工作状态项，动作完成后不驻留进程

#### Scenario: 配置出现或消失
- **WHEN** 用户在项目中创建 `.winc/sftp.json` 并保存，或删除配置文件
- **THEN** 插件重新读取配置缓存并相应启用或移除状态栏项与监听订阅

### Requirement: 项目级界面可见性与 Winc 版本要求
插件 SHALL 通过 `when.projectFiles` 将文件/文件夹/项目菜单限制为仅在存在 `.winc/sftp.json` 或 `.vscode/sftp.json` 的项目中显示；Winc SSH 远程工作区不支持本插件（不加载配置、不注册 watcher、隐藏状态栏、拒绝动作，页面仅显示本地工作区提示），清单级启用条件待 Winc issue #3514 通过后独立加入；MUST NOT 声明侧栏图标按钮、标题栏按钮或快捷键。全局/遍历所有配置的动作（配置、上传/下载整个项目、上传变更文件、三种同步、取消全部传输）位于项目菜单；依赖具体配置的动作（SFTP：远程浏览器、上传变更文件、打开 SSH 终端、测试连接，以及文件夹上传/下载/同步）位于具体配置所属的文件夹菜单，文件菜单只保留该文件所属配置的上传/下载/强制/对比。插件清单 MUST 要求 Winc `>=0.4.1-nightly.4`（capabilities revision 48 提供 `winc/showPage`），不提供旧版降级入口。

#### Scenario: 无关项目无界面组件
- **WHEN** 项目不含任何 SFTP 配置文件
- **THEN** 工具栏、侧栏、状态栏与菜单均不出现本插件的常驻组件

#### Scenario: 配置文件出现后菜单出现
- **WHEN** 用户在项目中创建 `.winc/sftp.json` 后重新加载项目状态
- **THEN** 满足条件的 SFTP 菜单项出现，且没有侧栏图标按钮

#### Scenario: 低于最低版本
- **WHEN** 使用 Winc 0.4.0 或 0.4.1-nightly.3 加载插件
- **THEN** 因清单要求 `>=0.4.1-nightly.4` 而无法启用插件（需要升级以使用 `winc/showPage`）

### Requirement: 工作区兼容性与文件访问
插件 SHALL 通过 Winc 文件 API（`winc/readFile`、`winc/writeFile` 等）读取配置、忽略文件与工作区文件并写入下载内容；**仅支持 Winc 本地工作区**（`workspace.remote` 非空时不加载配置、不注册 watcher、不显示状态栏、拒绝所有动作）。运行时状态（活动配置项、自动上传开关等）SHALL 存放在用户本地数据目录并按工作区标识隔离；View Content SHALL 使用系统缓存目录（`winc-sftp/cache/`）中的临时只读文件，不写入工作区；打开只读文件时 SHALL 清理超过 24 小时的旧缓存（Winc 无普通文件标签关闭钩子）。

#### Scenario: 本地工作区中的配置读取
- **WHEN** 当前 Winc 工作区为本地目录且存在 `.winc/sftp.json`
- **THEN** 插件经 Winc 文件 API 读取并解析该配置

#### Scenario: Winc SSH 远程工作区被禁用
- **WHEN** 当前 Winc 工作区位于 SSH 远程主机（`workspace.remote` 非空）
- **THEN** 插件不加载配置、不注册文件监听、不显示状态栏；动作被拒绝；若页面被打开或恢复，只显示“SFTP 插件仅支持本地工作区，不支持 Winc SSH 远程工作区”

#### Scenario: 状态不写入项目
- **WHEN** 用户切换活动配置项或启用/停用自动上传
- **THEN** 状态写入用户本地数据目录，不修改项目目录中的任何文件

### Requirement: 插件设置
插件 SHALL 在清单中声明扁平插件设置，至少包括 `debug`（详细日志）、`printDebugLog`（输出调试信息）与 `downloadWhenOpenInRemoteExplorer`（远程浏览器打开文件默认只读查看，默认值为 `true`），并通过 `winc/initialize` 与 `winc/settingsChanged` 读取其值。

#### Scenario: 打开调试日志
- **WHEN** 用户将 `debug` 设为 true
- **THEN** 插件向「SFTP 输出」页输出详细连接与传输日志，且不包含敏感凭据

#### Scenario: 修改远程浏览器默认行为
- **WHEN** 用户把 `downloadWhenOpenInRemoteExplorer` 设为 true（默认值）
- **THEN** 远程浏览器对文件打开动作默认使用 View Content（下载到系统缓存目录临时文件并以 `readOnly: true` 在编辑器中打开，不写入工作区）

### Requirement: 状态栏工作状态指示
插件 SHALL 在已配置项目中驻留时始终显示状态栏工作状态指示器，显示当前工作状态（空闲 / 上传中 / 下载中 / 同步中 / 删除中，按界面语言本地化），不显示冗余的配置/连接信息；状态栏项 SHALL 在项目无配置或插件停用时移除。远程浏览器的下载、删除、拖拽上传、打开前下载，以及保存自动上传、watcher 上传/删除与同步/项目传输 SHALL 正确切入和恢复工作状态。

#### Scenario: 状态栏显示工作状态
- **WHEN** 插件在已配置项目中驻留
- **THEN** 空闲时显示“空闲”（英文 Idle），传输中显示“上传中/下载中/同步中/删除中”，完成后恢复“空闲”

#### Scenario: 点击状态栏
- **WHEN** 用户点击状态栏项且当前 Winc 支持 `winc/showPage`
- **THEN** 插件通过 `winc/showPage` 打开远程浏览器；若 Winc 不支持该请求则给出本地化错误提示要求升级 Winc

### Requirement: 通知格式与本地化错误提示
所有面向用户的通知、错误分类、对话框标题、状态栏工作状态与页面文案 SHALL 来自 `locales/en-US.json` 与 `locales/zh-CN.json` 中按当前界面语言选择的词条；通知 SHALL 使用简短本地化「标题：描述」/「Title: description」文案，插件消息 MUST NOT 自带 `SFTP:` 前缀（Winc 会自动添加插件名前缀）。常见技术错误 SHALL 映射为可理解类别（未找到配置、缺少凭据或取消输入、私钥不可读、超时、无法连接、认证失败、权限不足、协议不支持符号链接等），未知错误统一提示“操作失败，详情见 SFTP 输出”；完整原始技术错误 SHALL 写入「SFTP 输出」日志。

#### Scenario: 上传失败
- **WHEN** 连接超时导致上传失败
- **THEN** 用户看到类似“上传失败：连接超时”的本地化短通知，完整技术错误写入「SFTP 输出」

#### Scenario: 未命中任何 context 的路径
- **WHEN** 用户在本地文件树对不属于任何已配置 context 的文件或文件夹点击上传菜单
- **THEN** 菜单仍可点击，但只显示一条非错误轻提示“无法操作：所选路径不在已配置的 context 范围内”（英文界面为对应英文提示），完整 `no configuration context matches ...` 仅写入调试日志而非通知或 stderr

#### Scenario: 中文与英文界面
- **WHEN** Winc 界面语言分别为 zh-CN 与 en-US
- **THEN** 通知、对话框标题（如密码/私钥口令/新建文件）、状态栏工作状态、远程浏览器按钮与提示均显示对应语言，且不出现未翻译的硬编码英文或动作 ID

### Requirement: 调试日志与传输记录
当插件设置 `debug` 或 `printDebugLog` 为 true 时，插件 SHALL 向「SFTP 输出」页写入调试级日志；开启 `printDebugLog` 时 SHALL 同时把 `[sftp][debug]` 行输出到 stderr（用于 Winc 插件运行记录）。普通日志记录 MUST NOT 无条件写入 stderr。开启调试日志后，上传、下载、Edit in Local 回写、目录列表、远程创建/删除、同步计划与汇总、符号链接处理等传输记录 SHALL 写入调试日志；本地路径 SHALL 使用工作区相对路径（多配置时包含 context 目录前缀，如 `0.debian/config.sh`），远程路径使用绝对路径；凭据 MUST NOT 出现在日志中。

#### Scenario: 上传/下载记录
- **WHEN** 开启调试日志并上传 `0.debian/config.sh` 到 `/home/liux/server/config.sh`，随后下载回来
- **THEN** 「SFTP 输出」包含 `uploaded 0.debian/config.sh -> /home/liux/server/config.sh (271 bytes)` 与 `downloaded /home/liux/server/config.sh -> 0.debian/config.sh (271 bytes)` 等记录

#### Scenario: 同步记录
- **WHEN** 开启调试日志并执行同步
- **THEN** 日志记录同步方向计划（transfer 数、deletion 数）、每个传输结果及最终 uploaded/downloaded/deleted/failed 汇总

#### Scenario: 关闭调试日志
- **WHEN** `debug` 与 `printDebugLog` 均为 false
- **THEN** 调试级传输记录不写入日志页且不输出到 stderr，错误仍写入「SFTP 输出」并在需要时显示本地化通知

### Requirement: 权限声明与降级
插件 SHALL 仅声明完成功能所必需的最小权限：`file` `scope: "all"`（工作区文件与工作区外的私钥、`~/.ssh/config`、绝对路径 `ignoreFile`）、进程权限覆盖插件自身 `.winc-bin/winc-sftp` 与 `.exe`（满足 Winc 对 `main.command` 所有声明平台的激活权限校验）、进程权限 `git` 且通过 `args` 限定为 `status --porcelain=v1 -uall`、以及进程权限 `ssh`（`winc/openTerminal` 打开 SSH 终端）。插件 MUST NOT 申请 `terminals` 权限，因为其只打开/控制自己创建的终端，不调用 `winc/listTerminals` 或 `winc/pasteTerminalText`。当用户未授予某项权限导致操作不可用时，插件 SHALL 返回可理解的错误说明，不得静默失败或崩溃。

#### Scenario: 插件清单权限集合
- **WHEN** 检查 `plugin.json` 的 `permissions`
- **THEN** 只包含 file(all)、插件自身进程（Unix/Windows）、带固定 args 的 `git` 进程权限与 `ssh` 进程权限，不包含 `terminals`

#### Scenario: 未授予文件权限
- **WHEN** 用户未授予插件所需文件权限且触发上传
- **THEN** 插件提示缺少权限并说明需要在插件设置中授权

#### Scenario: 未授予 `git` 或 `ssh` 进程权限
- **WHEN** 插件需要启动 `git status --porcelain=v1 -uall` 或 `ssh` 但未获对应进程权限
- **THEN** 插件提示权限被拒绝且不影响其他已完成配置功能

### Requirement: 多语言词条完整性
插件 SHALL 提供简体中文与英文界面文案（`locales/en-US.json` 与 `locales/zh-CN.json`），两个文件 MUST 拥有完全相同的 key 集合且值非空；除品牌词（如 `SFTP`）外，中文词条 MUST 包含中文文本且不得与英文相同；插件清单 `%key%` 与源码中引用的词条 MUST 全部存在。CI SHALL 运行 `scripts/check-locales.py` 校验上述规则，防止翻译遗漏。插件 MUST NOT 在用户可见位置硬编码未本地化的英文/中文消息。

#### Scenario: 词条检查
- **WHEN** 在插件目录运行 `python3 scripts/check-locales.py`
- **THEN** 输出 `locales OK: N keys, en-US and zh-CN in sync`；若任一 key 缺失、未翻译或引用了不存在的 key，则退出非零并列出问题

#### Scenario: 中文与英文界面
- **WHEN** Winc 界面语言为简体中文或英文
- **THEN** 插件页面、命令、菜单、设置项、状态栏、对话框标题与通知显示对应语言文案

### Requirement: 多插件仓库布局与独立版本管理
仓库 SHALL 按 Winc Registry 规范把每个插件放在 `plugins/<目录名>/` 下；本插件目录为 `plugins/sftp/`，其中包含 `plugin.json`、`README.md`、`README.zh-CN.md`、`LICENSE`、`CHANGELOG.md`、`locales/`、`icons/`、构建/发布脚本；插件的 README SHALL 说明其读取/保存/发送的数据范围。仓库 SHALL 允许同一仓库中存在多个插件：每个插件拥有独立的 `plugin.json` 版本、独立的 `<目录名>-v<版本>` Release tag、独立的工作流与独立的 Winc Registry 注册文件；某个插件目录内容改动时只升该插件版本，其他插件版本不受影响。

#### Scenario: 多插件独立发版
- **WHEN** 仓库后续新增第二个插件 `plugins/other/`
- **THEN** 它使用自己的 `version`、`<目录名>-v<版本>`（如 `other-v1.0.0`）tag、独立工作流（`master` 只监听 `plugins/other/plugin.json`，PR 监听其插件目录/相关 CI 文件）与独立注册文件 `plugins/<id>.toml`，自动创建的 tag 不会与 `sftp-v*` 冲突

#### Scenario: 插件目录符合市场规范
- **WHEN** 检查仓库结构与插件目录
- **THEN** 插件位于 `plugins/sftp/`，包含规范要求的 manifest、README、LICENSE、翻译与资源，注册文件 path 为 `"plugins/sftp"`

### Requirement: 构建触发策略
为支持同仓库多插件并避免每次 push 全量构建：`master` 的 push 工作流 MUST 只监听该插件的 `plugins/<name>/plugin.json`（版本/发版变更）；PR 工作流 SHALL 监听 `plugins/<name>/**` 及相关 CI 脚本/工作流并运行词条检查、`cargo test --locked`、release 构建与 `winc plugin check`（不发布）；另提供 `workflow_dispatch` 手动触发。工作流文件 SHALL 包含面向后续插件的注释模板（触发策略、权限、tag 命名空间、替换位置），供每个新插件复制为独立工作流。

#### Scenario: PR 校验
- **WHEN** 提交修改 `plugins/sftp/**` 或相关 CI 脚本/工作流的 PR
- **THEN** CI 执行词条检查、单元测试、release 构建与插件清单检查，任一失败则工作流失败且不发布

#### Scenario: 普通 push 不触发全量构建
- **WHEN** 推送只修改 README/源码或 CI 文档且未改变 `plugins/sftp/plugin.json` 的 master 提交
- **THEN** 不会触发该插件的六平台构建与发布流程（PR 或 workflow_dispatch 仍可手动验证）

#### Scenario: 后续插件复用工作流
- **WHEN** 在本仓库新增第二个插件
- **THEN** 可复制 `.github/workflows/sftp.yml` 并按其注释替换插件目录、`plugin.json` 触发路径、tag 前缀与脚本路径，复用相同的六平台构建、Release、`main.binaries` 回写与内置 `github.token` 约定

### Requirement: 六平台 ZIP 与 macOS 合并构建
插件 SHALL 支持在 Linux、macOS、Windows 的 x64 与 arm64 架构上由 GitHub Actions 构建。构建产出 `sftp-<platform>.zip`，ZIP 根目录 MUST 直接包含 `winc-sftp` 或 `winc-sftp.exe`（Winc 会解压到 `.winc-bin/`，不得多套一层 `.winc-bin/`），Unix 二进制保留可执行位。

#### Scenario: 多平台构建
- **WHEN** GitHub Actions 在任一受支持平台与架构上构建插件
- **THEN** 六个平台均产出可被 Winc 作为代码插件主进程启动的 ZIP，且 `winc plugin check` 返回 `0 errors, 0 warnings`

### Requirement: macOS 单 runner 双架构构建
Linux/Windows 的四个目标 SHALL 使用各自原生 runner 矩阵构建；macOS x64 与 arm64 两个目标 SHALL 合并在同一个 `macos-latest` Apple Silicon job 中顺序交叉编译（Xcode SDK 支持 arm64 主机构建 x86_64 目标），以减少稀缺 macOS ARM64 runner 的排队等待，并分别产出 `sftp-macos-x64.zip` 与 `sftp-macos-arm64.zip`。

#### Scenario: macOS 单 runner 构建
- **WHEN** 工作流运行到 macOS 构建阶段
- **THEN** 只需调度一个 `macos-latest` job，在其中依次构建 `x86_64-apple-darwin` 与 `aarch64-apple-darwin` 并打包两个 ZIP

### Requirement: 自动提交 main.binaries
发版 SHALL 由 `plugins/sftp/plugin.json` 变化的 `master` push（或手动 `workflow_dispatch`）触发，不需要也不应手工预先推送 Release tag。`release` job 从 `plugin.json` 的 `version` 推导 tag `sftp-v<version>`：若 tag 已存在则跳过并提示升版本；若不存在，则运行 `scripts/update-binaries.py` 计算 6 个 ZIP 的 SHA-256 与字节数写入 `main.binaries`（`url` 指向本仓库该 tag 的 Release 资产），生成本次更新的提交（提交信息包含 `[skip ci]` 避免再次触发工作流）并推送到 `master`。自动提交需要 Actions 写权限，使用内置 `github.token`。

#### Scenario: 自动回写 main.binaries
- **WHEN** 更新 `plugins/sftp/plugin.json` 的 `version` 并推送 `master`
- **THEN** `release` job 将 6 个 ZIP 的 URL/sha256/size 写入 `main.binaries`，生成带 `[skip ci]` 的提交并推回 `master`

### Requirement: 在 main.binaries 自动提交上打 tag 并创建 Release
`release` job 完成自动提交后 SHALL 在该提交（而非旧提交）上创建 tag `sftp-v<version>` 并创建 GitHub Release，上传六个 `sftp-<platform>.zip`（使用 `gh release create --target <commit>`）。若 tag 已存在则跳过发布并提示升版本；仅改文档/CI 的提交可带 `[skip ci]`。

#### Scenario: 推送 master 自动发版
- **WHEN** 更新 `plugins/sftp/plugin.json` 的 `version` 与 `CHANGELOG.md` 并推送 `master`（无需手动打 tag）
- **THEN** CI 构建 6 个平台 ZIP，`release` 生成包含 `main.binaries` 的自动提交并推回 `master`，再在该提交上创建 tag `sftp-v<version>` 与 GitHub Release；tag 指向包含 `main.binaries` 的提交

#### Scenario: tag 已存在
- **WHEN** `plugin.json` 变化的 `master` push（或手动 `workflow_dispatch`）时 `sftp-v<当前 version>` 已存在
- **THEN** `release` job 跳过发布并输出提示要求先升版本，不修改 `plugin.json`、不移动已有 tag；仅改文档/CI 的提交可带 `[skip ci]` 且不会触发全量构建

#### Scenario: 自动提交不触发循环
- **WHEN** 工作流用带 `[skip ci]` 的提交把更新后的 `plugin.json` 推回 `master`
- **THEN** 不会再次触发本工作流的 push 运行

### Requirement: Registry PR 自动提交与更新
工作流 SHALL 使用 Repository secret `GHP_TOKEN`（能推送用户 `winc-registry` fork 并向上游开 PR；MUST NOT 依赖无法跨仓库的 `github.token`）运行 `publish-registry-pr.py`。脚本 SHALL 确保 fork 存在并基于上游 `main`，在分支 `plugin/<plugin id>` 上写入或更新 `plugins/<plugin id>.toml`（取自 `plugin.json` 的 id、version、categories 与本次发布提交 SHA），推送后创建 PR；同分支已有打开的 PR 时更新其标题与正文而不重复创建。PR 正文 MUST 包含 Release 与 GitHub Actions 构建记录链接。

#### Scenario: 发版后自动创建 Registry PR
- **WHEN** 新版本 Release 与 `main.binaries` 提交成功
- **THEN** `registry-pr` job 自动同步 `winc-registry` fork，写入 `plugins/liux.sftp.toml`（`path = "plugins/sftp"`、`version`、含 `main.binaries` 的 `commit`），推送 `plugin/liux.sftp` 分支并创建 PR，正文附带 Release 与 Actions 链接

#### Scenario: 已存在打开的 PR 时更新
- **WHEN** `plugin/liux.sftp` 分支已有打开的 Registry PR
- **THEN** 脚本更新分支提交与 PR 标题/正文，不创建重复 PR

### Requirement: Registry PR 前置检查
创建或更新 Registry PR 前，脚本 SHALL 先读取上游 `main` 的 `plugins/<plugin id>.toml` 并检查：若上游已收录相同 `version` 与 `commit`，则直接跳过不创建 PR；若上游已存在相同 `version` 但 `commit` 不同，则 MUST 失败并提示先提升版本（已发布版本不可变）；若存在其他分支打开的 PR 修改同一注册文件，则 MUST 失败并给出 PR 链接以避免重复。若同分支 `plugin/<plugin id>` 已有打开 PR，则更新该 PR 而不是新建。

#### Scenario: 已收录当前版本
- **WHEN** 上游 `main` 的注册文件中 `version` 与 `commit` 均与本次发布一致
- **THEN** 脚本输出 already registered 并跳过，不创建重复 PR

#### Scenario: 同版本不同提交
- **WHEN** 上游已登记相同 `version` 但 `commit` 与本次不同
- **THEN** 脚本报错并要求先提升 `version`，不创建 PR

#### Scenario: 其他分支已有打开 PR
- **WHEN** `winc-registry` 存在其他分支打开的 PR 修改同一个 `plugins/<id>.toml`
- **THEN** 脚本列出冲突 PR 链接并失败退出，不创建重复 PR

### Requirement: Registry PR 的触发与错误提示
只要 `release` job 产出了当前版本的 tag/commit，`registry-pr` job SHALL 运行：新 Release 成功后自动创建 PR；若当前版本 tag 已存在（push master 或 `workflow_dispatch`，release 跳过发布），也 SHALL 使用该 tag 指向的提交运行，以补齐或更新 Registry PR（注册已与上游一致时脚本直接跳过）。缺少 `GHP_TOKEN` 或 token 无权限时 job SHALL 失败并输出明确错误，提示配置可操作 fork/PR 的 PAT；已完成的 Release 不受影响。

#### Scenario: 非新 Release 时补齐/更新 Registry PR
- **WHEN** 当前版本 tag 已存在（`plugin.json` 变化的 push master 或手动 `workflow_dispatch`）
- **THEN** release job 跳过发布并解析 tag 提交，`registry-pr` job 使用该提交与当前版本创建或更新 Registry PR；若注册文件已与上游一致则直接跳过

#### Scenario: 缺少 GHP_TOKEN
- **WHEN** 仓库未配置 `GHP_TOKEN` 或 token 无权限
- **THEN** `registry-pr` job 失败并输出明确错误提示；已完成的 Release 不受影响

### Requirement: Winc Registry 首次收录
首次收录时插件作者 SHALL 在 `DEEIX-AI/winc-registry` 提交新增 `plugins/liux.sftp.toml` 的 PR（通常由上述 `registry-pr` job 自动创建，也可手动提交），注册文件 MUST 固定 `repository = "lx0758/Winc-Plugins"`、`owner_id`、`repository_id`、`path = "plugins/sftp"`、`version` 与包含完整 `main.binaries` 的完整 `master` commit SHA，并按 `[[authors]]` 署名；PR SHALL 附 GitHub Actions 构建记录链接。社区代码插件的下载 URL MUST 以本仓库 GitHub Release 开头，且 `main.binaries` 覆盖所有平台/架构；按 Registry 规则，社区代码插件仅在高于 0.4.0 的 Winc 市场显示。后续更新通过 PR 修改对应注册文件的 `version` 与 `commit`。

#### Scenario: 提交 Winc Registry
- **WHEN** 在 `DEEIX-AI/winc-registry` 添加注册文件 PR
- **THEN** 注册文件固定本仓库的 `path = "plugins/sftp"`、`version = "0.1.0"` 与包含完整 `main.binaries` 的 commit，Registry 校验通过

#### Scenario: 同一仓库多插件
- **WHEN** 仓库后续新增其他插件并分别发布
- **THEN** 每个插件在 Registry 拥有独立注册文件，各自固定自己的 `path`/`version`/`commit`，不受其他插件发版影响
