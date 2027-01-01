# Proposal

## Why

Winc 命令面板中每份插件页面都会生成“SFTP: 打开「<页面标题>」”条目；当前插件额外声明了 `SFTP 命令` 页面且页面标题自带 `SFTP` 前缀，导致命令面板出现重复前缀并暴露一个与菜单/远程浏览器功能重叠的独立命令页。进一步确认只读带行号的“插件输出”是 Winc 内置的「查看输出」标签，插件自建的「调试输出」页面与 `printDebugLog` 设置重复且鸡肋。因此移除 SFTP 命令页、自定义调试输出页与 `printDebugLog` 设置，只保留远程浏览器页面，日志统一写入 stderr 由 Winc 内置插件输出展示。

## What Changes

- 移除 `page:liux.sftp.actions`（SFTP 命令页）与 `page:liux.sftp.log`（自定义调试输出页）及其渲染、事件处理与状态；清单只保留 `remote` 页面。
- 远程浏览器页面标题去掉 `SFTP` 前缀，改为「远程浏览器」/ `Remote Explorer`；错误/信息/传输日志写入 stderr，由 Winc 内置只读「查看输出」标签展示（带行号），不再维护自建日志页。
- 移除 `printDebugLog` 设置，`debug` 统一控制是否写入详细连接与传输日志。
- 更新插件 README 与集成测试：验证清单只剩 `remote` 页面、`actions` 与 `log` 页面不再渲染、stderr 日志包含传输与调试记录；原命令页按钮动作仍可通过菜单/直接动作调用。
- 更新 `simplify-sftp-pages` OpenSpec change 同步 `sftp/runtime`、`sftp/remote-explorer`、`sftp/transfer`、`sftp/connection` 的页面与日志输出要求。

## Capabilities

### New Capabilities
- 无新增能力。

### Modified Capabilities
- `sftp/runtime`: 插件仅声明 `remote` 页面（无 `SFTP` 前缀标题）；移除 `printDebugLog`，日志统一写入 stderr 供 Winc 内置插件输出展示。
- `sftp/remote-explorer`: 页面门控不再包含 SFTP 命令页入口。
- `sftp/transfer`: 动作不再通过 SFTP 命令页调用；传输调试日志写入 Winc 插件输出（stderr）。
- `sftp/connection`: 连接错误详情日志写入 Winc 插件输出（stderr）。

## Impact

- 清单与代码：`plugins/sftp/plugin.json`、`src/app.rs`、`src/state.rs`、`src/ui.rs`、`src/project.rs`、`locales/{zh-CN,en-US}.json`。
- 测试与文档：`plugins/sftp/tests/integration_test.py`、`plugins/sftp/README.md`、`plugins/sftp/README.zh-CN.md`。
- 不影响插件版本号、发布流程或权限声明；移除页面后不改变已有菜单动作与远程浏览器行为。
