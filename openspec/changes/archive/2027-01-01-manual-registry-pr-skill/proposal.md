# Proposal

## Why

发布工作流原先在 `release` 成功后自动运行 `registry-pr` job 创建/更新 Winc Registry PR，需要维护 `GHP_TOKEN` 仓库 secret，并且 Agent 也可能在未获用户授权时通过修改版本号推送触发新版本。需要移除自动创建 PR 的自动化，把 Registry 提交改为由项目技能在用户明确授权后手动执行，同时用根目录 `AGENTS.md` 严格约束 Agent 未经授权不得发布新版本。

## What Changes

- **移除自动创建 Registry PR**：删除 `.github/workflows/sftp.yml` 的 `registry-pr` job、`GHP_TOKEN` 相关说明/权限与脚本路径触发；工作流只负责构建与创建 GitHub Release，不再自动 fork/推送/创建或更新 `DEEIX-AI/winc-registry` PR。
- **创建项目技能**：新增 `.agents/skills/winc-plugin-release/SKILL.md`，指导经授权后的发布流程（版本/CHANGELOG、本地校验、push 触发 CI、核对 Release/main.binaries/tag、手动提交/更新 Registry PR）及 PR 模板要素；把原 `.github/scripts/publish-registry-pr.py` 移入技能 `scripts/` 并支持 `--body-file`，作为仅手动调用的辅助脚本。
- **新增根目录 `AGENTS.md`**：明确“未经用户在当次对话中明确授权，Agent MUST NOT 发布新版本或执行任何发布/Registry 操作”，列出禁止行为、什么不算授权以及授权后的执行边界。
- 更新根/插件 README 中发布与 Registry 说明，去掉 `GHP_TOKEN` 与自动 `registry-pr` 描述，指向项目技能与 `AGENTS.md`。
- 更新 `sftp/runtime` Spec：移除自动 Registry PR 相关要求，新增授权门禁、手动 Registry PR 流程与技能约束。

## Capabilities

### New Capabilities
- 无新增 `sftp/*` 能力；发布技能与 `AGENTS.md` 通过 `sftp/runtime` 的发布流程要求约束。

### Modified Capabilities
- `sftp/runtime`: 移除 `Registry PR 自动提交与更新`、`Registry PR 前置检查`、`Registry PR 的触发与错误提示` 三个自动流程要求；新增发布授权门禁与手动 Registry PR 技能要求；修正 `Winc Registry 首次收录` 中关于自动 `registry-pr` job 的描述。

## Impact

- CI：`.github/workflows/sftp.yml` 删除 `registry-pr` job 与 `GHP_TOKEN` 依赖；只保留 `test`/`build`/`macos`/`release`。
- 项目配置与技能：新增 `AGENTS.md`、`.agents/skills/winc-plugin-release/{SKILL.md,references/registry-pr-template.md,scripts/publish-registry-pr.py}`；删除 `.github/scripts/publish-registry-pr.py`。
- 文档：`README.md`、`README.zh-CN.md`、`plugins/sftp/README.md`、`plugins/sftp/README.zh-CN.md`。
- 运行影响：不再自动创建 Registry PR，发布工作流不会因 `GHP_TOKEN` 缺失/权限问题失败；后续 Registry 提交需用户授权后由 Agent/用户手动运行技能脚本与本地 `gh` 登录。
