# Proposal

## Why

Winc Registry 对 `liux.sftp 0.1.0` 的审核（PR #247）指出了多项安全与数据完整性问题：SFTP 未校验服务器主机密钥、远程服务器返回的恶意文件名可逃出工作区、克隆项目的配置可通过 `sshCustomParams`/`host` 注入 `ProxyCommand`、上传全部会泄露 `.git` 与含密码的配置文件、同步时远程列目录失败会被当作空目录并删除本地文件、编辑配置/远程新建会覆盖已有内容、编辑器缓冲区会把 GBK/UTF-16 文件转成 UTF-8、FTP 断线后不重连、多配置远程浏览器操作会落到第一个配置。

这些问题已在 `0.1.1` 中修复并发布；需要建立 OpenSpec 跟踪，将这些安全与数据完整性行为写入 `sftp/*` 主 Spec，作为后续回归检查与 Registry 审核依据。

## What Changes

- **SSH 主机密钥校验**：每跳 SFTP 连接都对照 `~/.ssh/known_hosts` 校验主机密钥；未知密钥显示 SHA-256 指纹并询问信任，确认后才保存；已记录密钥不匹配时拒绝连接；后台任务不自动信任未知密钥。
- **远程路径安全**：校验服务器返回的条目名称与远程相对路径，拒绝 `..`、路径分隔符、NUL 与空名称；覆盖下载、递归下载、同步规划、删除、远程浏览器列表与缓存路径。
- **SSH 终端参数安全**：校验 `host` 为合法主机名/IP；对 `sshCustomParams` 做白名单/黑名单解析，拒绝 `ProxyCommand`、`LocalCommand`、`RemoteCommand`、`KnownHostsCommand`、`Include`、`PKCS11Provider`、`SecurityKeyProvider` 与 `-F`/`-E`/`-S`/`-O` 等可执行本地命令或加载配置/动态库的选项。
- **敏感路径始终排除**：上传全部、文件夹/拖拽上传、同步、监听与 Git 变更上传始终跳过 `.git`、`.winc/sftp.json` 与 `.vscode/sftp.json`（含嵌套副本）。
- **同步安全**：远程目录列举失败中止同步（仅明确的目录不存在视为空）；递归删除远端目录时不再把列举失败当作空目录。
- **覆盖保护**：编辑配置遇到已有损坏 JSON 时保留并打开原文件；远程新建文件/文件夹遇到同名目标时询问确认，默认取消。
- **编码保留**：仅当磁盘文件为合法 UTF-8 文本时使用编辑器未保存缓冲区；GBK、UTF-16 等非 UTF-8 文件上传磁盘原始字节。
- **连接与多配置健壮性**：FTP/FTPS 控制连接被服务器关闭后自动重连并重试一次；多配置时远程浏览器的上传、拖拽上传与新建文件使用当前选中的配置。
- 发布 `0.1.1`（`plugin.json` / `Cargo.toml` / `CHANGELOG.md`），更新 README 安全说明、集成测试与 Winc Registry 注册 PR。

## Capabilities

### New Capabilities
- 无新增能力；安全与数据完整性要求归入现有 `sftp/*` 能力。

### Modified Capabilities
- `sftp/connection`: 新增 SSH 主机密钥校验与信任、SSH 终端命令参数安全与 FTP 控制连接断线自动重连要求。
- `sftp/configuration`: 修改配置生成与打开行为，已有配置损坏时不得被模板覆盖。
- `sftp/transfer`: 新增受保护路径始终排除、远程路径/文件名安全校验、同步列目录失败中止与非 UTF-8 上传保留字节等要求，并更新未保存缓冲区与目录同步的既有要求。
- `sftp/remote-explorer`: 远程浏览器过滤不安全名称、多配置操作使用当前选中配置、新建远程目标前询问覆盖。
- `sftp/runtime`: 补充数据访问边界：仅在用户确认未知 SSH 主机密钥后写入 `~/.ssh/known_hosts`，以及 Registry 审核跟踪记录。

## Impact

- 代码：`plugins/sftp/src/backend/{mod.rs,sftp.rs,ftp.rs}`、`src/transfer.rs`、`src/ui.rs`、`src/app.rs`、`src/path.rs`、新增 `src/ssh.rs`、`src/wapi.rs`、`src/project.rs`、`src/state.rs`、`src/main.rs`。
- 测试与文档：`plugins/sftp/tests/integration_test.py`、`README.md`、`README.zh-CN.md`、`CHANGELOG.md`、`plugin.json`、`Cargo.toml`、`Cargo.lock`。
- 运行时数据：新增唯一的额外磁盘写入是用户确认信任未知 SSH 主机密钥后写入 `~/.ssh/known_hosts`；插件权限声明不变（`file`、`process` 自身/`git`/`ssh`）。
- 发布：`sftp-v0.1.1` Release（commit `e6ae534b626b5dc5f207ddce39c6bed65b1bfa7b`），Winc Registry PR #247 已更新为 `0.1.1`。
- 兼容性：不改变既有配置字段与菜单/权限模型；安全校验只收紧危险输入与覆盖行为。
