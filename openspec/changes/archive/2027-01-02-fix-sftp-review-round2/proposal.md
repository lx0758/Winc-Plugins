# Proposal

## Why

PR #247 第二轮审核指出 0.1.1 仍存在下载路径错位、SSH 参数白名单可绕过、同步误删本地文件、文件夹同步作用域错误、类型冲突方向错误、符号链接越界/丢失本地文件、大文件下载失败及 Git 变更删除行为未说明等问题；同时 0.1.1 的 Release 资产处于 Draft/缺失状态，导致按注册提交无法安装。深度扫描还发现 FTP 命令注入、Git 路径解析、原子重命名降级与临时文件命名、UI 状态残留等未报告问题。

## What Changes

- **下载**：修复 `download_path` 未把文件夹相对路径传给 `download_dir_recursive` 导致读取远程根同名文件；下载符号链接校验目标不越界；创建链接先临时后替换，失败不删除已有本地文件；支持 >16 MiB 文件绕过 `winc/writeFile` 16 MiB 限制直接写本地（带根目录/符号链接逃逸防护）。
- **同步**：根目录/远程列目录失败严格中止；FTP 550 不再一律当作目录不存在；Remote→Local 失败不删除本地；文件夹右键同步只同步所选文件夹；文件/目录类型冲突按方向替换目标侧且冲突删除先于传输（默认关闭 delete 不影响非目标侧）；临时上传使用唯一临时名，SFTP `posix-rename` 不支持时回退。
- **SSH 终端参数**：`sshCustomParams` 改为严格白名单，拒绝引号绕过、`-I`、`SmartcardDevice`、`PKCS11Provider` 等可执行/加载库选项。
- **Git 上传**：使用 `git status -z` 正确解析空格/引号/非 ASCII 路径；对 Git 删除对应远程文件在删除前询问（默认取消），并在 README 说明；配置/远程名称拒绝控制字符与 `..` 等危险路径（防 FTP 命令注入）。
- **发布状态**：明确要求 Registry 注册的 commit/tag/main.binaries 必须对应公开非 Draft 且可下载的 GitHub Release，修复当前 Draft `sftp-v0.1.1` 与缺失资产问题后再更新 PR #247。
- **深度扫描附带项**：配置切换重置待确认状态；修正 `LocalBackend::rename_atomic` 删除目标后的失败丢失风险；清理/处理已无 UI 入口的 `toggle-auto-upload` 等。

## Capabilities

### New Capabilities
- 无新增能力。

### Modified Capabilities
- `sftp/transfer`: 新增/明确下载路径映射、同步失败处理、文件夹同步作用域、类型冲突替换、符号链接安全、大文件写入、Git 变更解析与删除确认、控制字符校验、临时文件与重命名降级等要求。
- `sftp/connection`: 新增 SSH 终端参数白名单要求。
- `sftp/configuration`: 新增配置路径（`remotePath`/`context`）安全校验要求。
- `sftp/runtime`: 新增发布产物与 `main.binaries`/Registry 登记一致且可下载的要求。

## Impact

- 代码：`plugins/sftp/src/{transfer.rs,app.rs,ui.rs,wapi.rs,path.rs,ssh.rs,state.rs,config.rs,project.rs,backend/{sftp.rs,ftp.rs,local.rs}}`。
- 测试：`plugins/sftp/tests/integration_test.py` 与 Rust 单元测试扩展（子文件夹下载、同步失败/FTP 550/作用域/类型冲突、符号链接、大文件、SSH 参数绕过、控制字符、Git 路径/删除确认）。
- 文档与发布：`plugins/sftp/README.md`、`README.zh-CN.md`、`CHANGELOG.md`；待全部修复并通过测试后由用户授权重新升版发布正式 Release 并更新 PR #247 注册提交。
- 不改变插件权限声明、命令模型与页面集合。
