# Tasks

## 1. 项目骨架与插件清单

- [x] 1.1 在 `plugins/sftp/`（Winc Registry 仓库规范目录）建立插件结构（`plugin.json`、`Cargo.toml`、`src/`、`locales/`、`icons/`、`LICENSE`、`README.md`、`README.zh-CN.md`、`CHANGELOG.md`、脚本），仓库根目录提供 `README.md`/`README.zh-CN.md`，清单 `id` 使用 `liux.sftp`、`type: "code"`、`winc: ">=0.4.1-nightly.4"`、`manifestVersion: 1`；验证：`cargo check` 通过且 `winc plugin check .`（在 `plugins/sftp`）报告 `0 errors, 0 warnings`
- [x] 1.2 在 `plugin.json` 中声明页面（`remote` 远程浏览器、`actions` 命令页、`log` 输出页，均为按需标签页）、带 `when.projectFiles` 门控的文件/文件夹/项目菜单（无侧栏图标按钮、无快捷键、无 toolbar 按钮）、插件设置（`debug`、`printDebugLog`、`downloadWhenOpenInRemoteExplorer`）与最小权限（文件 `scope:"all"`、插件自身进程、`git` 进程、`ssh` 进程；不申请 `terminals`）；不声明快捷键与 toolbar 按钮；验证：`winc plugin check .` 通过，且无配置项目在 Winc 中不显示任何 SFTP 入口
- [x] 1.3 实现 `winc-plugin` 主进程骨架：`Handler::notify`/`request`、`winc/initialize` 解析（workspace、folders、settings）与能力检查（capabilities revision 及所需通知/请求）、locale 选择、退出处理与基础日志；验证：通过开发插件加载后进程能启动并响应一条测试动作，日志无未处理消息错误
- [x] 1.4 评估并固定 SSH/SFTP 与 FTP/FTPS 依赖（倾向 `russh` + `russh-sftp` 与 `suppaftp`，含 TLS 后端选择），记录选型结论到 `design.md` 的 Open Questions 或代码注释；验证：`cargo build` 成功且依赖树中无不可交叉编译的强制系统库

## 2. 配置能力（sftp/configuration）

- [x] 2.1 实现配置发现与优先级（`.winc/sftp.json` 优先，回退只读 `.vscode/sftp.json`，经 Winc 文件 API 读取）及基础字段解析（单对象、多配置数组、`context`、`protocol` 含 `local`、`downloadOnOpen` 布尔/`"confirm"`、未知字段忽略、FTPS 字段与 `ftps` 别名）；验证：单元测试覆盖发现优先级、四种结构与别名映射
- [x] 2.2 实现默认值与校验（端口 22/21、默认并发 4、超时 10000ms、必填 `host`/`username`/`remotePath` 错误提示）及 SFTP/FTP/同步/监听/浏览器扩展字段解析；验证：单元测试覆盖默认值与缺失必填字段提示
- [x] 2.3 实现多配置项与路径规则（`context` 路径映射、`remotePath` 规范化、`privateKeyPath`/`ignoreFile` 相对工作区、`agent` 的 `$ENV` 展开、`sshConfigPath` 映射、`remote` 引用报错）；彻底移除 `profiles`/`defaultProfile`/profile 合并，旧字段按未知字段忽略；验证：单元测试覆盖忽略旧 profile 字段与各路径规则
- [x] 2.4 实现 `SFTP: Edit Configuration`（无配置生成模板并打开，有配置打开现有文件）与活动配置项状态持久化（远程浏览器顶部配置下拉；无 Set Profile，移除 profile 状态与本地化词条）；验证：集成测试/手动验证生成与配置切换且项目目录无状态文件
- [x] 2.5 实现忽略规则引擎（`ignore` 与 `ignoreFile`、相对 `context` 的 gitignore 风格匹配、Force 绕过）；验证：单元测试覆盖目录/通配符/Force 场景
- [x] 2.6 实现凭据处理：缺密码、`passphrase: true`、`interactiveAuth`（布尔与字符串数组）通过 `showInput` 提示，`agent` 与 `privateKeyPath` 冲突告警，值仅会话内缓存且日志脱敏；验证：单元测试验证日志脱敏与冲突告警，手动验证密码框与多轮问答
- [x] 2.7 在 README/README.zh-CN 记录全部配置字段、默认值、FTPS 映射、多配置规则、已移除的 profile 字段与不支持项；验证：文档中的示例配置能被插件实际加载通过

## 3. 连接后端（sftp/connection）

- [x] 3.1 定义 `RemoteBackend` trait（含流式读写、lstat、rename/rename_atomic、ensure_dir、chmod、futimes、readlink/symlink）并实现 SFTP 后端：密码/私钥/口令/agent/keyboard-interactive 认证、保活 30s×2、超时、`algorithms` 覆盖与非法算法报错、`limitOpenFilesOnRemote` 句柄队列；验证：对本地 OpenSSH/SFTP 服务的集成测试通过，句柄上限与算法错误有用例
- [x] 3.2 实现 `hop` 单级/多级跳板（每跳私钥从上一跳文件系统读取）与 `sshConfigPath`/`sshCustomParams`（后者仅用于终端）及配置优先级；验证：集成测试覆盖单级/多级跳板与跳板机私钥，单元测试覆盖映射与优先级
- [x] 3.3 实现 FTP/FTPS 后端：`secure` 的 `true`/`"control"`/`"implicit"` 模式、`secureOptions` 证书校验、`passive` 被动模式、控制通道串行、`SITE CHMOD` 与 `MFMT` 探测/降级、LIST 解析容错、不支持符号链接跳过；验证：对本地 FTP/FTPS（显式/控制/隐式与自签名证书）服务的集成测试通过，降级场景有用例
- [x] 3.4 实现 `local` 协议后端并复用同一 trait；验证：使用 `protocol:"local"` 的传输与同步集成测试通过
- [x] 3.5 实现连接管理器：按连接身份缓存与失效、断线后自动重连、配置变更失效、测试连接与打开 SSH 终端（按右键路径解析所属配置，非 SFTP 配置打开 SSH 终端返回本地化错误）、错误分类（DNS/拒绝/超时/认证/TLS/配置）；验证：集成测试覆盖重连与失效，错误分类有单元测试，开发插件手动验证测试连接与终端动作
- [x] 3.6 在 README 记录四种后端的协议矩阵、认证方式、FTPS 模式与跳板说明；验证：按文档示例连接本地测试服务器成功

## 4. 传输与同步引擎（sftp/transfer）

- [x] 4.1 实现传输路径映射与源内容读取：上传/下载当前文件、文件夹、整个项目、本地多选（`context.paths`）、远程多选项；通过 Winc 文件 API 读写工作区文件；上传已打开文件时用 `winc/readFile` `unsaved:true` 读取编辑缓冲区；验证：单元测试覆盖映射路径，集成测试覆盖缓冲区优先与磁盘回退
- [x] 4.2 实现任务队列与并发：调度器、`concurrency` 上限、FTP 有效并发 1、进度事件、取消（`$/cancelRequest` 与「取消全部传输」中止流/FTP ABOR）、成功/失败汇总；验证：集成测试覆盖并发上限、FTP 串行、取消与部分失败汇总
- [x] 4.3 实现上传语义：`useTempFile` 写 `<目标>.new` 再重命名（`openSsh` 使用 `posix-rename@openssh.com`，否则删除后重命名）、失败清理临时文件、`filePerm`/`dirPerm`、SFTP 保留目标模式与源时间戳、FTP `MFMT` 降级告警；验证：集成测试覆盖临时文件、权限位、模式保留与时间戳
- [x] 4.4 实现符号链接复制（SFTP/local 读链接并创建，目标已存在忽略；FTP 跳过并记录）；验证：集成测试覆盖符号链接与 FTP 降级
- [x] 4.5 实现目录同步引擎：Local→Remote、Remote→Local、双向；秒级 mtime（含 `remoteTimeOffsetInHours`）与大小比较；`syncOption` 四项语义；双向不执行 delete；`delete` 前确认；验证：基于假后端与本地服务的单元/集成测试覆盖全部 `syncOption` 组合与偏移
- [x] 4.6 实现保存自动上传（`documentSaved` + `uploadOnSave` + context/ignore 过滤 + 跳过正在下载写入的路径）与文件监听（`watchFiles`/`filesChanged`、约 550ms 防抖、`watcher.files`、`autoUpload`、`autoDelete`、回环跳过）；验证：集成测试与开发插件手动验证保存触发、忽略跳过、watcher 上传/删除与回环排除
- [x] 4.7 实现「上传 Git 变更文件」：处理新增/修改/重命名/删除、多仓库选择、非 Git 提示、忽略规则；验证：测试覆盖四类变更、多仓库与非 Git 场景
- [x] 4.8 实现传输与同步命令入口：上传/下载当前文件、当前文件夹、项目、文件、文件夹及 Force 变体、`SFTP：上传变更文件`（项目级遍历所有配置且按各自 context 限定 git 变更；配置文件夹菜单仅处理所属配置）、三种同步（项目菜单遍历所有配置，文件夹菜单限定所属配置）、取消全部传输、切换自动上传、刷新远程浏览器，以及远程浏览器中的删除/新建文件/新建文件夹；不提供独立列出目录命令；验证：集成测试覆盖项目级与单配置 Git 变更上传 scope 等入口
- [x] 4.9 实现安全保护：下载覆盖存在未保存修改的文档前提示或跳过；上传失败保留原文件并报告；验证：单元测试与集成测试覆盖冲突提示与失败清理
- [x] 4.10 在 README 记录传输、同步、watcher、Git 上传与协议行为/限制；验证：文档列出的命令与配置项与实现一致

## 5. 远程浏览器、菜单与动作入口（sftp/remote-explorer）

- [x] 5.1 实现按需打开的 `remote` 页面骨架：顶部多配置项下拉选择（无 Profile）、远程根路径显示与刷新/上传/新建文件/新建文件夹按钮；目录懒加载、加载中占位、`remoteExplorer.filesExclude` 过滤、排序，以及树末尾「显示更多」分页；验证：集成测试覆盖渲染/选择/懒加载结构，开发插件手动验证过滤、分页与大目录不崩溃
- [x] 5.2 使用 Winc 原生 `tree` 节点实现远程目录树（对齐、层级缩进、展开/折叠、选中与键盘导航），替代早期在窄侧栏会错位换行的自定义 `box` 行；底部显示选中项操作栏（文件：下载/打开/对比/删除；文件夹：上传到此/删除），双击文件 600ms 内触发打开流程；验证：集成测试覆盖树渲染/选择/底部按钮与删除内联确认，开发插件手动验收
- [x] 5.3 实现文件打开与编辑流程：`downloadOnOpen` 三种取值、`downloadWhenOpenInRemoteExplorer`（默认 true）对应的 Edit in Local / View Content；View Content 下载到系统缓存目录临时文件并以 `readOnly: true` 打开，不写入工作区；Edit in Local 下载到本地映射路径，保存回写并避免与自动上传/监听重复；打开只读文件时清理超过 24 小时的旧缓存（Winc 无普通文件标签关闭钩子，无法在关闭瞬间删除）；验证：集成测试覆盖只读缓存打开与回写
- [x] 5.4 实现页面级拖拽上传（整页 `drop: true`，接收 `winc/drop` 本地文件/文件夹，上传到当前选中文件夹，未选中文件夹则上传到远程根目录）、本地-远程 Diff 与活动文件 Diff（`showDiff`，本地化标题与左右栏标题）、刷新当前目录/刷新活动远程文件、Reveal in Explorer / Reveal in Remote Explorer；验证：集成测试覆盖拖拽上传与 Diff，开发插件手动验证刷新与定位
- [x] 5.5 实现远程管理动作：新建远程文件、新建远程文件夹、删除远程项（删除前确认）并刷新视图；验证：开发插件手动验证三项操作及确认取消
- [x] 5.6 按配置归属重排菜单（全部带 `when.projectFiles` 门控）：项目菜单仅保留全局/遍历动作（配置、上传/下载整个项目、上传变更文件、三种同步、取消所有传输）；文件夹菜单增加 `SFTP：远程浏览器`、`SFTP：上传变更文件`、`SFTP：打开 SSH 终端`、`SFTP：测试连接`（页面通过 `main:liux.sftp.open-remote-explorer` + `winc/showPage` 打开并定位配置）；文件菜单保留上传/下载/强制/对比；移除侧栏图标按钮、快捷键、toolbar 按钮、Project 菜单中的 profile/配置级动作；验证：`winc plugin check .` 与集成测试通过
- [x] 5.8 `SFTP：远程浏览器` 从配置文件夹右键打开：解析路径所属配置、设置活动配置项、重置浏览器状态并通过 `winc/showPage`（Winc >=0.4.1-nightly.4 / revision 48）打开；非 SFTP 配置的 `SFTP：打开 SSH 终端` 弹出本地化错误提示；验证：集成测试覆盖多配置目标切换、showPage 调用与 FTP/local 配置错误提示
- [x] 5.7 在 README 记录远程浏览器交互、打开模式与全部命令入口；验证：文档中的每个动作都能在开发插件中找到并执行

## 6. 轻量激活与运行时（sftp/runtime）

- [x] 6.1 实现方案 A 生命周期：清单不声明 `main.documents`，进程仅由页面/动作启动；配置项目首次使用后通过 `winc/watchFiles` 订阅（含哨兵 `.winc/.sftp-keepalive`）与常驻状态栏工作指示器驻留；无配置项目不显示状态栏且不驻留；配置读取缓存避免重复失败读取；验证：集成测试覆盖 watcher 注册/上传/删除与状态栏空闲显示，开发插件验证保存自动上传生效
- [x] 6.2 实现状态栏工作状态指示器（空闲/上传中/下载中/同步中/删除中，本地化；点击在支持 `winc/showPage` 时打开远程浏览器，否则短提示）、本地化通知「标题：描述」（技术细节写「SFTP 输出」，context 未命中按方案 A 只发短轻提示）与日志页；`debug`/`printDebugLog` 控制调试日志及 stderr 镜像，传输记录本地路径为工作区相对路径；验证：集成测试覆盖状态栏、未命中提示与调试传输日志，日志不含凭据
- [x] 6.3 实现工作区兼容：配置/忽略/工作区文件均经 Winc 文件 API（含 `{path, remote}` 引用），运行时状态写本地数据目录，View Content 使用系统缓存目录且不写入工作区；**仅支持 Winc 本地工作区**：运行时检查 `workspace` 为 `WsPath::Remote` 后不加载配置、不注册 watcher、隐藏状态栏、拒绝动作，页面只显示本地工作区提示；清单级开关待 Winc issue #3514 通过后独立加入；验证：本地工作区读写/上传正常，切换配置后项目目录无新增状态文件，远程工作区动作被拒绝且页面提示本地化
- [x] 6.4 校验权限最小化与拒绝场景：仅声明文件 `scope:"all"`、插件自身进程（Unix/Windows）、`git` 进程与 `ssh` 进程；不申请 `terminals`（打开 SSH 终端只需 `ssh` 进程权限与 Winc 终端模块开启）；在 Winc 插件设置中撤销权限后提示可理解的错误，不崩溃、不静默失败；验证：逐项撤销权限手动验收
- [x] 6.5 完成 en-US/zh-CN 文案（全部用户可见通知/错误分类/对话框标题/页面按钮/状态栏均通过词条，80 个 key 完全对齐，清理废弃词条）、图标与 README（含数据访问说明）/CHANGELOG/LICENSE，并在 `plugin.json` 引用 `%key%`；新增 `scripts/check-locales.py` 并在 CI 执行；验证：词条检查通过且 `winc plugin check .` 返回 `0 errors, 0 warnings`

## 7. 测试与验收

- [x] 7.1 编写可重复运行的端到端测试脚本（`plugins/sftp/tests/integration_test.py`），自动拉起 Mock Winc（revision 48 + showPage）、本地 Paramiko SFTP、FTP/FTPS（明文、显式、仅控制通道）与自签名证书测试服务，覆盖上传、下载、未保存缓冲区、保存自动上传、watcher、忽略规则、私钥、原生树/底部操作栏、删除内联确认与列表刷新、同步+删除确认、项目级与单配置 Git 变更上传、拖拽上传、命令页、状态栏打开远程浏览器、多配置远程浏览器定位/SSH 终端/非 SFTP 错误、远程工作区禁用（状态栏隐藏/动作拒绝/页面提示）、调试日志传输记录、远程只读缓存打开与回写、Diff、context 根目录映射与方案 A 未命中提示；验证：一条命令跑完 SFTP/FTP/FTPS/FTPS-control-only 全部通过
- [ ] 7.2 在 Winc 内完成并记录手工验收清单（开发插件加载）：项目门控、按需激活、远程浏览器全部交互、打开模式、Diff、取消传输、状态栏与调试日志已随用户回归确认；仍需明确确认权限拒绝提示与 Winc SSH 远程工作区禁用提示（远程工作区下状态栏隐藏、动作被拒绝、页面提示仅支持本地工作区）；验证：清单记录逐项通过
- [x] 7.3 覆盖边界用例：大目录分页、Unicode/空格路径、非法或缺失配置、`remote` 引用报错、连接中断、覆盖未保存文档、临时文件清理；验证：对应用例加入自动化测试或验收清单并通过

## 8. 全平台构建与发布准备

- [ ] 8.1 配置 GitHub Actions：`master` push 仅监听 `plugins/sftp/plugin.json`（普通源码/文档 push 不触发全量构建），PR 监听插件目录及相关 CI 文件，另支持 `workflow_dispatch`；Linux/Windows 四目标原生矩阵 + macos x64/arm64 在单个 `macos-latest` job 顺序交叉编译；六平台 ZIP 根直接放二进制并保留可执行位；工作流含后续插件复用注释；自动回写 `main.binaries` 生成 `[skip ci]` 提交，并在该自动提交上创建 tag `sftp-v<version>`、GitHub Release 与上传 ZIP（无需手动 tag；tag 已存在则跳过）；验证：下一次升版本推送 `master` 后 CI 产出 6 个 ZIP、`main.binaries` 完整且 tag 指向自动提交
- [ ] 8.2 在 CI 中执行 `scripts/check-locales.py`、`cargo test --locked`、release 构建与 `winc plugin check .`；验证：CI 通过且检查结果 `0 errors, 0 warnings`，Release ZIP 可由 Winc 从 Git 安装或加载
- [x] 8.3 完成 Winc Registry 仓库布局与发布文档：迁移到 `plugins/sftp/`、根目录 README、插件数据访问说明、多插件独立版本/tag/工作流规则、`plugins/liux.sftp.toml` 注册模板（含 owner_id/repository_id/path/version/commit 要求）；验证：目录与文档符合 Winc Registry 规范
- [x] 8.4 实现 Registry PR 自动化：新增 `.github/scripts/publish-registry-pr.py` 与 `registry-pr` job，发版成功后使用 Repository secret `GHP_TOKEN` 自动 fork/同步 `DEEIX-AI/winc-registry`、更新 `plugins/liux.sftp.toml`（version、含 `main.binaries` 的 commit、作者与 categories）并在分支 `plugin/liux.sftp` 上创建/更新 PR，PR 正文含 Release 与 Actions 构建链接；创建 PR 前检查上游已收录的同版本/提交（相同则跳过、同版本不同提交则要求升版）、检查其他分支打开的同文件 PR 避免冲突；即使 tag 已存在（release 跳过），push master 或 `workflow_dispatch` 也会运行以补齐/更新 PR（注册一致时跳过），并处理缺少 token 的明确报错
- [ ] 8.5 配置 `GHP_TOKEN` 并实际生成 Winc Registry 首次收录 PR，等待 Registry 检查与维护者合入；验证：PR 通过检查并合入，市场可见（Winc > 0.4.0）

## Workflow follow-up

- 实现完成并通过验收后，按 OpenSpec 流程归档本次 change。
- 当前仓库已完成 `plugins/sftp/` 市场规范迁移；0.1.0 Release 与 `main.binaries` 已生成；发布工作流已改为 `master` push 自动提交 `main.binaries` 并在该提交上自动打 tag 创建 Release（无需手动 tag）；Registry 自动 PR job 已实现，待配置 `GHP_TOKEN` 生成并合入首次收录 PR 后归档本 change。
