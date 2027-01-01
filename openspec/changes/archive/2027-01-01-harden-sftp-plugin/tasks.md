# Tasks

> 本 change 为 0.1.1 已交付修复的补录跟踪；实现位于提交 `84054d8`，发布位于 `e6ae534` / `sftp-v0.1.1`。

## 1. SSH 连接与主机密钥安全

- [x] 1.1 在 SFTP 握手处理器中实现主机密钥校验：对照 `~/.ssh/known_hosts`，未知密钥经 `Prompter.confirm` 显示 SHA-256 指纹并默认取消，确认后保存，密钥变化/解析失败拒绝连接，后台任务不自动信任；验证：集成测试中首次连接信任后篡改 `known_hosts`，`test-connection` 返回主机密钥错误
- [x] 1.2 为每跳 `hop` 创建带对应 host/port 的握手处理器，并在允许交互时放宽握手超时以覆盖用户确认；验证：`cargo test` 与多级跳板相关测试通过
- [x] 1.3 在 `Prompter`/`HostPrompter` 中增加 `confirm`、`allows_prompt` 与 `log`，并更新用户错误提示映射；验证：`cargo test` 通过且集成测试断言主机密钥错误提示
- [x] 1.4 重构 FTP worker 为可重放请求/统一应答，连接错误时断开重连并重试一次；验证：集成测试在 FTP 服务器关闭控制连接后上传成功
- [x] 1.5 更新 README 中英文“安全与数据完整性”与数据访问说明（含 `known_hosts` 写入边界）；验证：`python3 scripts/check-locales.py` 通过且文档描述与测试一致

## 2. 传输、同步与路径安全

- [x] 2.1 强化 `remote_is_safe` 并新增 `validate_remote_entry_name`，在下载、递归下载、打开/Diff/缓存、同步与递归删除路径中校验；验证：单元测试覆盖 `..`/分隔符/空名，集成测试中恶意远端条目被过滤且无法写出工作区
- [x] 2.2 实现 `is_always_excluded` 并在忽略规则、目录遍历、上传、拖拽、同步、监听与 Git 变更上传中强制跳过 `.git`、`.winc/sftp.json`、`.vscode/sftp.json`；验证：单元测试 + 集成测试 `upload-project`/`upload-changed-files` 断言远端不存在这些路径
- [x] 2.3 修改同步规划：远程列目录失败仅在明确“不存在”时视为空目录，其余错误中止同步；递归删除不再吞掉列目录错误；验证：集成测试对无权限远程子目录启用 `delete: true`，本地文件保持存在
- [x] 2.4 新增 `wapi::read_file_for_upload`，非 UTF-8 磁盘文件上传原始字节，仅 UTF-8 文件使用未保存编辑器缓冲区；验证：集成测试 GBK 与 UTF-16LE 上传后字节完全一致，UTF-8 未保存缓冲区测试仍通过
- [x] 2.5 更新 README 与 CHANGELOG 中的传输/同步安全行为；验证：文档 review 与 `git diff --check`

## 3. SSH 终端、配置与远程浏览器安全

- [x] 3.1 新增 `src/ssh.rs` 安全构造 `ssh` argv，校验 `host` 并解析/过滤 `sshCustomParams` 危险选项；验证：单元测试覆盖 `ProxyCommand`/`LocalCommand`/`Include`/`-F`/恶意 host，集成测试拒绝危险参数且不打开终端
- [x] 3.2 修改 `SFTP: Config`：配置损坏时保留原文件并打开，仅无配置时生成模板；验证：集成测试写入非法 JSON 后执行配置动作，文件内容保持不变且打开 `.winc/sftp.json`
- [x] 3.3 远程新建文件/文件夹在目标已存在时询问确认且默认取消，不再静默截断；验证：集成测试取消覆盖后远程文件内容保持不变
- [x] 3.4 远程浏览器过滤不安全条目，且上传/拖拽/新建默认目标使用当前选中配置而非第一个配置；验证：集成测试多配置切换后上传落到选中配置远端根，恶意条目不出现在渲染树
- [x] 3.5 更新 README 中英文关于覆盖保护、多配置行为与 SSH 参数安全的说明；验证：文档与集成测试命名一致

## 4. 发布与 Registry 跟踪

- [x] 4.1 将 `plugin.json`、`Cargo.toml`、`Cargo.lock` 升至 `0.1.1`，补充 `CHANGELOG.md` 0.1.1 安全/修复记录；验证：`winc plugin check .` 0 错误 0 警告
- [x] 4.2 修复 Registry PR 更新脚本：使用 REST `PATCH /pulls/{number}` 替代需要 `read:org` 的 `gh pr edit`；验证：`python3 -m py_compile .github/scripts/publish-registry-pr.py` 通过，发布工作流成功更新 PR #247 注册文件
- [x] 4.3 发布 `sftp-v0.1.1` 并更新 Winc Registry PR #247 的注册版本/提交、正文与逐条修复说明；验证：Release 存在 6 个平台资产，PR #247 的 `plugins/liux.sftp.toml` 为 `0.1.1` 且指向 `e6ae534b626b5dc5f207ddce39c6bed65b1bfa7b`

## 5. 集成验证

- [x] 5.1 运行 `cargo test`（20 passed）与 `cargo fmt --check`；验证：命令退出码 0
- [x] 5.2 运行完整集成测试（SFTP/FTP/FTPS、主机密钥、路径穿越、SSH 参数、受保护路径、同步失败、覆盖确认、编码、FTP 重连、多配置）；验证：输出 `ALL TESTS PASSED`
- [x] 5.3 运行 `openspec validate harden-sftp-plugin --strict`；验证：校验通过无错误

## Workflow follow-up

- 维护者回复/批准 PR #247 后，审阅并归档本 change，把 5 份 delta spec 同步进 `openspec/specs/sftp/*`。
- 如后续有新的安全修复，更新本 change 的任务或在归档后新建 change。
