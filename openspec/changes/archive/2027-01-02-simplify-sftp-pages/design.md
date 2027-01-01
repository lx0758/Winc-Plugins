# Design

## Context

参见 `proposal.md - Why`。Winc 根据 `contributes.pages` 为每个页面生成命令面板入口“<插件名>: 打开「<页面标题>」”。原页面标题 `SFTP：远程浏览器`、`SFTP 输出`、`SFTP 命令` 会使命令面板出现重复的 `SFTP:`，且 `actions` 页面的全局按钮与右键菜单/远程浏览器功能重叠。

## Goals / Non-Goals

**Goals:**
- 只保留 `remote` 页面，页面标题不带 `SFTP` 前缀。
- 删除 `actions` 与 `log` 页面渲染与事件处理代码，日志改由 Winc 内置只读「查看输出」展示。
- 保持菜单动作、远程浏览器与现有测试能力不变。

**Non-Goals:**
- 不改变菜单项名称（右键菜单仍使用 `SFTP：…` 前缀）。
- 不调整插件版本号或触发新的发布（需按 `AGENTS.md` 获得用户授权）。
- 不改变 Winc 内置只读输出标签的实现（「查看输出」由 Winc 提供，带行号）。

## Decisions

1. **直接删除 `actions` 页面而非隐藏**：从 `plugin.json` 移除页面贡献，删除 `render_actions`、`handle_actions_click`、`action_tabs` 与 `winc/click`/`winc/pageOpened`/`winc/pageClosed` 的 `actions` 分支。这样 Winc 不再生成“打开「SFTP 命令」”命令，也没有无入口的死页面。备选：仅从清单删除但保留代码，会留下死代码；不采用。
2. **页面标题由词条控制且不重复插件名**：`page.remote` 改为「远程浏览器」/`Remote Explorer`；命令面板显示 `SFTP: 打开「远程浏览器」`。`log` 页面与 `printDebugLog` 设置移除，日志交给 Winc 内置插件输出。
3. **保留已有 `run_action` 分支**：`toggle-auto-upload`、`config` 等动作处理保留（菜单或测试仍可直接调用），只移除命令页上的按钮入口；避免扩大改动范围。
4. **日志统一写入 stderr**：`AppState::log` 将带时间/级别/消息的行写到 stderr，由 Winc 捕获并显示在内置只读插件输出标签（带行号）；`info`/`error` 始终写入，`debug` 由 `debug` 设置控制；移除内存日志缓冲与自定义日志页。

## Risks / Trade-offs

- [原通过命令页触发的动作不再有 UI 入口] → 配置、上传/下载、同步、取消传输、远程浏览器刷新等仍有菜单或远程浏览器入口；`toggle-auto-upload` 暂无菜单入口但保留处理分支，可在后续按需要加入菜单。
- [旧配置仍设置 `printDebugLog`] → 该设置不再声明，旧值被忽略；需要详细日志时启用 `debug`。
- [用户需刷新开发插件以看到新标题] → 本地重新构建 `.winc-bin` release 产物并提示重新加载插件。
