# Tasks

## 1. 移除 SFTP 命令页与调整页面标题

- [x] 1.1 从 `plugins/sftp/plugin.json` 的 `contributes.pages` 移除 `actions` 与 `log` 页面，仅保留 `remote`；同时移除 `printDebugLog` 设置；验证：集成测试断言清单页面 ID 为 `["remote"]`
- [x] 1.2 删除 `actions` 与 `log` 页面的渲染与事件处理：`ui::render_actions`/`render_log`/`handle_actions_click`/`handle_log_click`、`AppState.action_tabs`/`log_tabs`/内存日志与 `app.rs` 对应分支；验证：`cargo test` 与集成测试通过，`actions`/`log` 页面不再产生渲染
- [x] 1.3 页面标题词条改为无 `SFTP` 前缀：`page.remote = 远程浏览器 / Remote Explorer`，移除 `page.actions`、`actions.hint`、`page.log`、`log.*`、`setting.printDebugLog.*`；验证：`python3 scripts/check-locales.py` 通过（72 keys）
- [x] 1.4 `AppState::log` 将信息/错误/调试日志写入 stderr，移除 `printDebugLog` 与内存日志状态，未知错误提示指向插件输出；验证：`rg 'SFTP 输出|SFTP Output|printDebugLog|page\.log'` 在插件代码/词条中无残留（归档历史除外）

## 2. 测试、文档与 Spec

- [x] 2.1 更新 `tests/integration_test.py`：替换 actions/log 页面测试为移除断言与直接动作测试，MockHost 收集 stderr 并断言传输/调试/错误日志，补充清单页面断言；验证：完整集成测试输出 `ALL TESTS PASSED`
- [x] 2.2 更新 `plugins/sftp/README.md` 与 `README.zh-CN.md`：移除 SFTP 命令页与自定义日志页说明，改为写入 Winc 内置插件输出；移除 `printDebugLog` 设置说明；验证：文档中无 SFTP 命令页/自定义日志页描述
- [x] 2.3 新增 OpenSpec change `simplify-sftp-pages` 的 proposal/design/spec delta/tasks；验证：`openspec validate simplify-sftp-pages --strict` 通过

## 3. 本地构建与验证

- [x] 3.1 运行 `cargo fmt --check`、`cargo test`、`cargo build`、集成测试与 `winc plugin check`；验证：全部通过（20 单元测试、集成测试 ALL TESTS PASSED、插件检查 0 错误 0 警告）
- [x] 3.2 使用 `make linux` 与 `make windows` 构建 release 产物并同步到主仓库 `.winc-bin`/`dist`；验证：`.winc-bin/winc-sftp` 与 `.winc-bin/winc-sftp.exe` 为最新 release 产物

## Workflow follow-up

- 待用户确认后可归档 `simplify-sftp-pages` 并同步主 Spec。
