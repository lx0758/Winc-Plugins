# Design

## Context

参见 `proposal.md - Why`。当前插件仅支持本地工作区；安全修复分布在连接层、传输/同步引擎、远程浏览器、配置入口与 UI 状态共享层。现有约束：Winc 插件权限保持 `file` + `process(自身/git/ssh)` 不变；Winc 交互对话框只在用户动作后的短窗口内可用且会消耗交互；后台任务（`allow_prompt=false`）不能弹窗；FTP 后端通过单 worker 线程串行执行命令；Windows/macOS/Linux 均需编译。

## Goals / Non-Goals

**Goals:**
- 将 0.1.1 已实现的安全与数据完整性行为记录为可验证的设计约束，并保证实现细节与主 Spec 对齐。
- 在不改变插件权限声明和既有配置字段的前提下拦截主机密钥伪造、路径穿越、SSH 参数注入、敏感文件泄露、误删与编码破坏。
- 为关键路径提供可回归的单元/集成测试。

**Non-Goals:**
- 不实现完整 Winc SSH 远程工作区支持，不改变远程工作区禁用策略。
- 不引入新的第三方运行时依赖或新的进程权限。
- 不重做远程浏览器的 Winc 交互模型（仍遵守一次用户动作尽量一次对话框的限制）。

## Decisions

### 1. SSH 主机密钥使用 russh `Handler::check_server_key` + `Prompter.confirm`
- 在 `Client` handler 中携带当前 `SftpLink` 的 `host/port` 与共享 `Prompter`；每跳连接单独创建 handler。
- 先用 `russh::keys::check_known_hosts` 对照 `~/.ssh/known_hosts`：匹配放行；`Err(KeyChanged)`/解析错误直接拒绝并记录日志；未匹配时显示 SHA-256 指纹，调用 `Prompter.confirm`（Winc `showPick`，默认选中“取消”），确认后 `learn_known_hosts` 写入并用 `Ok(true)` 继续。
- `Prompter` 增加 `allows_prompt()`；允许交互时握手超时延长以覆盖用户确认时间，后台 `allow=false` 时 `confirm` 直接返回 `false`，避免自动信任。
- 备选：使用 `ssh-keyscan` 或调用系统 `ssh` 校验会引入新进程权限/依赖，且无法在后台静默；不采用。

### 2. 远程路径安全集中在 `path.rs` 并覆盖所有写入/删除入口
- 新增 `validate_remote_entry_name`（拒绝空/`.`/`..`/分隔符/NUL）与加强 `remote_is_safe`（拒绝 `..` 与 NUL）；`WsPath::join_rel` 丢弃 `..` 段作为纵深防御。
- 下载、递归下载、同步规划、递归删除、远程打开/Diff/缓存路径均先校验；递归下载/删除使用 `remote_join(remote_dir, 服务器条目名)` 重建路径，不信任服务器返回的完整 path；`list_remote` 过滤不安全条目。
- 备选：只在下载写文件前检查本地路径会漏掉同步删除与远程路径读取；不采用。

### 3. SSH 终端参数使用独立校验模块 `src/ssh.rs`
- `host` 采用白名单字符集（字母数字与 `.-_:[]%`），禁止 `-` 开头、空白、`@`、`/` 与控制字符。
- `sshCustomParams` 先做支持引号的 tokenizer，再按短选项解析：`-o` 解析选项键（大小写不敏感）并拒绝危险键（含 `ProxyCommand`/`LocalCommand`/`RemoteCommand`/`KnownHostsCommand`/`Include`/`PKCS11Provider` 等）；`-F/-E/-S/-O` 一律拒绝；仅允许已知无参标志和带值选项，禁止非选项 token。
- 备选：简单按空白拆分再拒绝含 `ProxyCommand` 子串容易被引号、连写 `-oProxyCommand` 或 `-F` 配置绕过；不采用。

### 4. 受保护路径用后缀匹配且同时进入 ignore 与遍历层
- `is_always_excluded(rel)` 检查任意 `.git` 路径段，且路径尾部为 `.winc/sftp.json` 或 `.vscode/sftp.json`（支持嵌套与拖拽文件夹顶层目录前缀）。
- `TransferContext::is_ignored` 纳入该规则，同时在目录遍历（`collect_local_tree`、同步 `list_local_entries`、拖拽树遍历）、显式上传、Git 变更上传与监听中显式跳过，确保 `force=true` 也不能绕过；下载受保护路径直接拒绝，避免远端覆盖本地配置。
- 备选：只改默认 ignore 列表会在用户覆盖 `ignore` 或使用 Force 时失效；不采用。

### 5. 同步列目录失败区分“不存在”与真实错误
- `plan_sync_dir` 远程 `list` 失败时仅当错误信息明确匹配不存在语义（如 `no such file`/`not found`/`does not exist`/本地 `os error 2`/FTP `550`）才当作空目录，其余错误立即向上传播终止同步。
- `remove_remote_tree` 不再 `unwrap_or_default`，列举失败直接报错。
- 备选：给 `RemoteBackend` 引入结构化错误类型更精确，但改动面大且现有错误字符串覆盖主要协议；当前以集中判定函数隔离该启发式。

### 6. 覆盖保护与编码保留
- 配置动作先调用 `load_config(true)` 并区分 `Ok(None)` 与 `Err`：`Err` 时通过读取 `.winc/sftp.json`/`.vscode/sftp.json` 确认存在的原文件并打开，不写模板。
- `create_remote_entry` 在写入前 `lstat` 目标；存在时使用 `showPick` 确认（以“取消”为默认项），未确认则返回取消错误。由于 Winc 对话框限制，若第二次对话框不可用会返回取消，仍能保证不丢文件。
- 新增 `wapi::read_file_for_upload`：先读磁盘原始字节；仅当字节为合法 UTF-8 文本（不含 NUL）时尝试读取未保存编辑器缓冲区，否则上传磁盘字节。`upload_file_at`/`upload_file_at_with_target`/拖拽文件上传统一使用它。
- 备选：引入编码探测/转码库处理 GBK/UTF-16 编辑器缓冲区，但 Winc 编辑器文本本身可能已做有损解码，无法可靠还原；直接使用磁盘字节最安全。

### 7. FTP worker 请求与应答解耦以支持重试
- 将 `FtpCmd` 拆为可重放的 `FtpRequest` 与统一 `FtpReply`；worker 线程在 `execute` 返回连接错误时丢弃连接、重新 `ensure_connected` 并重试一次，再发送应答。
- 扩充连接错误识别字符串（EOF、421、管道断开、超时、常见 OS 错误码）；重试仍失败则清空连接并返回错误。
- 备选：仅在发送命令前做 NOOP 探测不能覆盖操作中途断开；不采用。

### 8. 多配置浏览器显式解析当前配置
- UI 侧新增 `active_remote_context`：读取当前状态中的 `active_entry` 并调用 `context_for_entry`，用于上传、拖拽上传与新建的默认根目录；`config_entry_for_remote` 继续优先匹配 `active_entry_index` 再回退最长 remoteRoot 匹配。
- 配置切换时沿用现有 `reset_for_config()` 清空选中项，避免旧配置路径串用。

### 9. Registry PR 更新改用 REST API
- 发布脚本原来的 `gh pr edit` 会触发需要 `read:org` 的 GraphQL 查询，导致仅有 `repo` 范围 PAT 时失败；改为 `gh api --method PATCH repos/.../pulls/N` 更新 title/body（reopen 同理），保持发布工作流在最小 token 权限下可完成。

## Risks / Trade-offs

- [`known_hosts` 路径取决于运行环境 HOME] → 集成测试将 `HOME` 隔离到临时目录，避免污染真实用户 `known_hosts` 与状态；插件依赖 russh 默认 home 解析，跨平台行为与 OpenSSH 一致。
- [未知主机确认依赖 Winc 对话框可用性] → `showPick` 默认选项为取消，后台任务不弹窗也不自动信任；最坏情况是首次自动任务失败并记录日志，用户手动执行交互动作后可信任。
- [同步“目录不存在”依赖错误字符串匹配] → 仅匹配保守集合，真实连接/权限/超时错误不会被误判；测试覆盖权限错误中止与远程新目录不存在继续规划两种场景。
- [严格 `sshCustomParams` 白名单可能拒绝用户自定义的冷门 ssh 选项] → 保留常用连接/认证/超时选项，拒绝的项会得到明确错误；安全优先。
- [非 UTF-8 文件忽略未保存缓冲区修改] → 用户对 GBK/UTF-16 文件的未保存编辑不会自动上传，需保存后再上传，以确保编码不被破坏；已在 README 说明。
- [Winc 单次交互可能无法连续弹两个对话框] → 覆盖确认默认取消，最坏情况下用户需先删除目标再新建，不会静默丢数据。
- [FTP 重试只进行一次] → 避免无限重试和重复写操作；第二次失败按普通错误上报。

## Migration Plan

- 版本从 `0.1.0` 升至 `0.1.1`，无需迁移配置或状态文件。
- 已发布 `sftp-v0.1.1` Release 与 `main.binaries`，Winc Registry PR #247 的注册文件更新到新 commit；后续归档本 change 将增量要求同步进 `openspec/specs/sftp/*`。
- 回滚：如新安全校验造成阻断，可回退到 0.1.0 Release，但需同步回退对应的安全修复说明。
