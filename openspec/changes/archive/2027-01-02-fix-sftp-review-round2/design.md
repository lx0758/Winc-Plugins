# Design

## Context

参见 `proposal.md - Why`。当前插件只支持本地 Winc 工作区；第二轮反馈集中在传输/同步安全、下载路径与符号链接、大文件写入与 SSH 参数校验，另有发布产物状态与深度扫描发现的边界缺陷。`simplify-sftp-pages` change 仍为活跃状态，本 change 的 delta 以新增要求为主，避免依赖其归档顺序。

## Goals / Non-Goals

**Goals:**
- 修复 PR #247 第二轮全部阻断项与两个小问题，所有修复都有可回归的 Rust 单元测试或集成测试。
- 通过严格白名单与结构化路径校验消除同类绕过面，而不是继续追加黑名单特例。
- 不改变插件版本/权限/菜单模型；发布与 Registry 更新继续遵守 `AGENTS.md` 的授权规则。

**Non-Goals:**
- 不在本 change 中实际发版或修改 PR #247（修复完成后由用户授权另行发布）。
- 不支持 Winc SSH 远程工作区，不引入新进程/网络权限。
- 不重构远程浏览器交互与页面模型（除状态切换清理外）。

## Decisions

### 1. 下载子文件夹传递 context 相对路径
`download_path` 把 `rel` 作为 `download_dir_recursive` 的 `rel_dir` 传入；递归内部相对路径（`src/index.html`）用于 `ctx.remote_path`、ignore 判断与日志，本地目标仍基于所选本地文件夹拼接 entry 名。新增单元/集成测试覆盖远程根与子目录同名文件。

### 2. SSH 终端参数改为白名单
在 `src/ssh.rs` 中维护安全 `-o` 键白名单（如 `ConnectTimeout`、`ConnectionAttempts`、`ServerAliveInterval`、`ServerAliveCountMax`、`TCPKeepAlive`、`Compression`、`PreferredAuthentications`、`PubkeyAuthentication`、`PasswordAuthentication`、`IdentitiesOnly`）与最小短选项白名单（`-4/-6/-C/-q/-v/-N` 等）；删除 `-I`，拒绝引号/控制字符/非选项 token。`-o` 键解析先去引号与空白再小写匹配白名单，未命中一律拒绝。测试覆盖引号 ProxyCommand、`SmartcardDevice`、`PKCS11Provider`、`-I` 等。

### 3. 同步错误分类与删除保护
- 删除 `is_missing_remote_path` 中的裸 `550` 匹配；只匹配明确不存在短语并排除 permission/denied/access denied。
- 根目录 `rel_dir == ""` 的远程列举失败一律返回错误；`RemoteToLocal` 方向的远程子目录列举失败也一律返回错误（不计划删除本地）；`LocalToRemote`/`Both` 子目录明确不存在时可视为空以创建。
- 同步删除仍保留一次统一的确认对话框（默认取消），并确保错误时根本不生成删除计划。
- 测试：SFTP `remotePath` 拼错、SFTP 不可读子目录、FTP 550 权限拒绝、FTP/SFTP 新建远程子目录。

### 4. 文件夹级同步作用域
引入 `SyncScope { entry_index, rel: Option<String> }`（或等价参数）：项目菜单生成各配置的 `rel=None`；文件夹菜单通过 `config_for_path` 找到配置并用 `strip_root(ctx.base)` 计算 `rel`（空表示配置根）；`sync_entries` 对每个 scope 以 `ctx.base/rel`、`ctx.remote_path(rel)` 与 `rel` 启动 `plan_sync_dir`，执行阶段仍以 `ctx.base` 为本地基准按完整 `rel` 操作。删除路径基于绝对本地/完整远程路径，确保只影响所选子树。

### 5. 同步类型冲突方向化与执行顺序
`plan_sync_dir` 类型冲突分支不再固定 `LocalToRemote`：
- `LocalToRemote`：仅 `DeleteRemote`（目标侧）后上传本地源；本地为目录则 `UploadDir` 并对远端目标递归 `LocalToRemote`。
- `RemoteToLocal`：仅 `DeleteLocal`（目标侧）后下载远端源；远端为目录则 `DownloadDir` 并对本地目标递归 `RemoteToLocal`；绝不对远端生成删除。
- `Both`：按双方 mtime 选择较新一侧作为源，替换较旧目标侧；时间相同/不可比较时跳过并记录，避免对称删除。
- 类型冲突的删除会在同步执行阶段先于普通传输执行（或将该冲突动作与前置删除作为有序动作执行），修复当前“删除在传输之后导致写目录失败/数据丢失”的问题；普通多余文件删除仍保持现有确认流程与 `delete` 开关约束。
- `ignoreExisting`/`skipCreate` 在冲突分支按选项遵守。

### 6. 符号链接下载安全与原子替换
- 校验 `target`：拒绝绝对路径（`/`、盘符、UNC）与 `\\` 前缀；以链接父目录为起点做词法解析，拒绝任何逃出 `ctx.base`/工作区根的目标；解析失败不创建。
- 先在目标同目录创建临时链接（随机后缀），成功后再替换现有本地路径；失败保留原文件并计入 failed，不虚增成功计数；清理临时链接。
- Windows 依据目标类型尝试 `symlink_file`/`symlink_dir`（或失败回退另一种），避免总是文件链接；替换前不删除已有目标直到新链接已创建成功。

### 7. 大文件下载直接本地写入
Winc `winc/writeFile` 的 `PLUGIN_TEXT_LIMIT` 为 16 MiB（分块写 `length` 总长度也受此上限约束），因此 `wapi::write_file` 对 >16 MiB 文件：仅允许 `WsPath::Local`，校验目标路径（含父目录 canonicalize）位于工作区或 `winc-sftp/cache` 根内且路径组件无符号链接逃逸，然后以同目录唯一临时文件写入并原子替换；小文件继续走 `winc/writeFile`。失败清理临时文件并返回错误。测试 17 MiB 下载及 symlink 逃逸拒绝。

### 8. Git 变更上传解析与删除确认
- 使用 `git status --porcelain=v1 -z -uall -- <pathspec>`，按 NUL 解析条目（支持 `R`/`C` 双路径格式），正确处理空格、引号、非 ASCII 与重命名；保留目录前缀剥离逻辑。
- 收集 `D`（删除）项的目标远程文件；若存在待删除项，使用一次本地化确认（默认取消）后再执行删除；取消则不上传/删除并清晰提示。README 中英文记录删除/重命名影响。
- 测试含空格文件名、删除取消与确认。

### 9. 控制字符与配置路径校验
- `validate_remote_entry_name` 增加拒绝所有 ASCII 控制字符（含 CR/LF/NUL/DEL）；`create_remote_entry` 使用同一规则；FTP 命令拼接路径前保证安全。
- `ConfigSet::parse`/`parse_config` 校验 `host`/`remotePath`/`context`/`hop` 不含控制字符，`remotePath`/`context` 不含 `..` 段；无效配置明确报错。

### 10. 原子重命名与临时文件
- `write_remote_file` 使用唯一临时名（例如 `.target.<pid>.<counter>.tmp` 或原文件名加随机后缀），失败清理；`SftpBackend::rename_atomic` 遇到 `OpUnsupported`/等效错误返回 `Ok(false)` 让上层走回退，而不是报错终止上传；其他错误保留错误语义。
- `LocalBackend::rename_atomic` 先 rename 临时文件到目标，失败时不预先删除目标；若目标存在先备份/回滚再做替换，避免失败丢文件。
- `SftpBackend::with_session` 保持失效逻辑；可选补充连接错误时重试一次（不在此 change 强制，列为后续）。

### 11. 发布产物校验
在发布技能与 Registry 脚本/流程中增加发布前检查：查询 GitHub Release 非 Draft、资产可 HTTP HEAD/GET、`main.binaries` 的 URL/sha256/size 与资产一致、tag 指向包含 `main.binaries` 的 commit；不满足则停止且不更新 Registry PR。当前 Draft `sftp-v0.1.1` 需清理/重发。

### 12. 其他深度扫描修复
- `RemoteUiState::reset_for_config` 清空 `pending_open`/`pending_delete`/busy？至少清空两个待确认路径，防止切换配置后确认旧路径。
- `toggle-auto-upload` 动作已无 UI 入口，删除对应死动作或重新加入菜单（建议删除无入口动作与状态读写；若保留需在 README 必说明入口）。
- 私有密钥路径包含空格时 `open-ssh-terminal` 被 `validate_plain_value` 拒绝，改为只拒绝控制字符/换行（路径作为 argv 不需要禁空格）。
- 审查上传/下载/同步路径解析在本地已有符号链接时的写入逃逸：`wapi::write_file` 直写路径与 `download_dir_recursive` 写入前做本地根包含校验。
- `parse_hop` 的 `port` 当前直接 `as u16`（超范围会回绕）且未校验空主机/交互认证数组元素类型；改为与顶层配置一致的 1..=65535 校验与非空 host 校验。
- `config_entry_for_remote` 与 `remote_path_for_cache` 在循环配置时使用 `resolve_entry(index)?`，单个损坏配置会阻断其他有效配置；改为跳过无效项并继续匹配。

## Risks / Trade-offs

- [大文件直接本地写入绕过 Winc 文件 API] → 仅限 `WsPath::Local` 且做根目录 canonicalize/符号链接校验，保留缓存/工作区边界；Winc 文件监听会捕获磁盘变化。
- [同步缺失目录判定依赖错误文本] → 根目录与 RemoteToLocal 一律拒绝失败，缩小宽松匹配范围；后续可将 AppError 扩展为结构化 NotFound/PermissionDenied。
- [SSH 白名单可能拒绝用户冷门选项] → 明确报错并列出不支持选项，README 给出允许的常用选项集合；安全优先。
- [类型冲突 `Both` 选择规则与原有实现不同] → 以 mtime 选择较新，无法比较则跳过并记录，避免误删任一侧。
- [Git 删除确认可能中断批处理] → 默认取消、一次确认处理所有删除项；README 说明行为。
- [Draft Release 修复需要发布操作] → 需用户明确授权后才能升版/重发/更新 PR，本计划只准备并验证代码与本地产物。
