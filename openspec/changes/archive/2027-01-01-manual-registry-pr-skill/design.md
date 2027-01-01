# Design

## Context

参见 `proposal.md - Why`。发布工作流当前位于 `.github/workflows/sftp.yml`（作为本仓库后续插件模板），Registry 辅助脚本位于 `.github/scripts/publish-registry-pr.py`。OpenCode 会自动发现项目技能 `.agents/skills/<name>/SKILL.md`（本仓库约定使用 `.agents` 目录）并加载根目录 `AGENTS.md`。

## Goals / Non-Goals

**Goals:**
- 让 CI 发布流程只做构建与 GitHub Release，不对外创建 Registry PR、不依赖 `GHP_TOKEN`。
- 为授权后的发布与 Registry PR 提交提供可重复、可审计的项目技能与辅助脚本。
- 用根目录 `AGENTS.md` 与技能描述双重门禁，防止 Agent 未经授权擅自发版。

**Non-Goals:**
- 不改变现有版本发布工作流（push `plugin.json` 触发六平台构建、自动回写 `main.binaries`、创建 tag 与 Release）的行为。
- 不自动归档/同步本次 OpenSpec change（由用户后续决定）。
- 不移除 `plugins/sftp/scripts/update-binaries.py`（仍由 release job 使用）。

## Decisions

1. **删除而非禁用 `registry-pr` job**：彻底移除 job、`GHP_TOKEN` 引用、脚本路径触发与 job 级 outputs；避免 workflow_dispatch/PR 意外执行或文档误导。备选：保留 job 加 `if: false`，仍会在 workflow 中暴露 secret 与脚本，不如删除干净。
2. **技能与脚本打包在一起**：把脚本移到 `.agents/skills/winc-plugin-release/scripts/`，并增加 `--body-file` 以支持符合 Winc Registry 模板的完整 PR 正文；脚本仍执行原有的重复/冲突检查与 REST 更新，避免人工遗漏。备选：把内容全部写成 SKILL.md 的 `gh`/`git` 命令，易出错且难复用；内置脚本更稳定。
3. **授权门禁双层保护**：`AGENTS.md` 为强制规则，技能 description/第 0 节再次要求检查授权范围；脚本 docstring 声明只能手动运行。避免仅靠提示词或 CI 行为约束。
4. **项目技能位置使用仓库约定的 `.agents/skills/`**：按用户要求与仓库约定放在 `.agents/skills/winc-plugin-release/`（与全局 `~/.agents/skills` 结构一致），不放在 `.opencode/`。

## Risks / Trade-offs

- [Agent 忽略 AGENTS.md 或把修复请求误当授权] → 在 AGENTS.md 列出“什么不算授权”，技能 description 也明确不触发普通修复/检查；技能第 0 节要求先确认范围。
- [手动运行脚本缺少 CI 环境变量] → 脚本按本地 `gh` 登录工作，要求 `gh auth status` 可用；不再依赖 `GITHUB_ACTOR`（缺失时回退到 fork owner/昵称）。
- [既有规范/文档引用旧自动 job] → 已同步更新 `sftp/runtime` delta、根/插件 README；`harden-sftp-plugin` 历史任务保留历史提交描述，后续归档前可说明已迁移。
- [PR 正文质量依赖 Agent/用户填写] → 技能提供 `references/registry-pr-template.md` 模板与检查清单，脚本支持 `--body-file` 直接落盘完整正文。
