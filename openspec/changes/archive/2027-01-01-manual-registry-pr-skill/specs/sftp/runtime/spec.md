# Spec Delta

## REMOVED Requirements

### Requirement: Registry PR 自动提交与更新
**Reason**: 自动创建/更新 Winc Registry PR 需要维护 `GHP_TOKEN` secret，且在发布流程中引入自动对外操作；现改为用户明确授权后由项目技能手动执行。
**Migration**: 使用项目技能 `.agents/skills/winc-plugin-release/SKILL.md` 及随技能分发的 `scripts/publish-registry-pr.py`，在用户授权后手动创建或更新 Registry PR；发布工作流不再包含该 job。

### Requirement: Registry PR 前置检查
**Reason**: 自动 job 移除后不再作为 CI 流程的强制要求；但相同的前置检查保留在手动技能脚本中，仍作为手动提交时的约束。
**Migration**: 通过项目技能运行 `scripts/publish-registry-pr.py`，由脚本继续执行相同版本/commit、冲突 PR 与上游已有登记的检查。

### Requirement: Registry PR 的触发与错误提示
**Reason**: 工作流不再自动运行 Registry PR job，因此不存在自动触发的错误处理要求。
**Migration**: 在用户授权后手动执行项目技能流程；不再需要仓库配置 `GHP_TOKEN`，使用本机已登录的 `gh`（`repo` 权限即可）。

## ADDED Requirements

### Requirement: 发布授权门禁
未经用户在当次对话中明确授权，Agent MUST NOT 执行任何发布相关操作：不得修改插件/清单版本号或新增发布版本 CHANGELOG、不得推送会触发发版工作流的版本提交、不得创建/移动/删除 Release tag、不得创建或更新 GitHub Release/资产/main.binaries，也不得向 `DEEIX-AI/winc-registry` 创建或更新收录 PR。修复问题、跟进反馈、检查 PR 或建立 Spec 跟踪 MUST NOT 被视为发布授权；不确定时应停止并询问用户。

#### Scenario: 未授权时拒绝发版
- **WHEN** 用户只要求修复插件问题或检查 PR，Agent 拟升级版本或推送版本变更
- **THEN** Agent 不修改版本号、不推送、不创建 tag/Release/Registry PR，并先向用户确认是否授权发布以及发布范围

#### Scenario: 授权范围受限
- **WHEN** 用户只授权创建 GitHub Release 而未授权提交 Winc Registry PR
- **THEN** Agent 只执行发布步骤，不创建或更新 Registry PR，并等待用户进一步授权

### Requirement: 手动 Registry PR 与发布技能
`.github/workflows/<plugin>.yml` MUST NOT 包含自动创建或更新 Winc Registry PR 的 job，也 MUST NOT 依赖 `GHP_TOKEN` secret；Release 成功后仅完成构建、`main.binaries` 回写、tag 与 GitHub Release。仓库 SHALL 提供项目技能 `.agents/skills/winc-plugin-release/SKILL.md`，在用户明确授权后指导发布与手动提交/更新 Registry PR；技能脚本 SHALL 保留上游已登记版本/commit 检查、同版本不同 commit 报错、其他分支冲突 PR 报错、同分支已有打开 PR 原地更新、PR 正文模板要素（Summary 表格、上游提交链接、审核要点、校验结果、Release 与 Actions 链接）等要求。

#### Scenario: CI 不再自动提交 Registry PR
- **WHEN** 发版提交推送到 `master` 且 `release` job 成功创建 Release
- **THEN** 工作流结束，不 fork/推送 `winc-registry`，不创建或更新 Registry PR，也不要求配置 `GHP_TOKEN`

#### Scenario: 授权后手动提交 Registry PR
- **WHEN** 用户在发布后明确授权提交 Winc Registry PR
- **THEN** Agent 按项目技能准备完整 PR 正文并运行技能脚本，使用本机 `gh` 创建/更新 PR，并报告 PR 链接与检查状态

### Requirement: 发布工作流与文档同步
根目录 `AGENTS.md` SHALL 包含发布授权强制规则；发布工作流注释、仓库 README 与插件 README MUST 说明工作流不会自动创建 Registry PR，并指向项目技能与 `AGENTS.md`；发布脚本的自动调用不得出现在 CI 中。

#### Scenario: 文档与工作流一致
- **WHEN** 检查 `.github/workflows/sftp.yml`、根/插件 README 与 `AGENTS.md`
- **THEN** 文档一致说明 Registry PR 需授权后手动提交，工作流中没有 `registry-pr` job 或 `GHP_TOKEN` 引用

## MODIFIED Requirements

### Requirement: Winc Registry 首次收录
首次收录时插件作者 SHALL 在用户明确授权后，通过项目技能手动在 `DEEIX-AI/winc-registry` 提交新增 `plugins/liux.sftp.toml` 的 PR；注册文件 MUST 固定 `repository = "lx0758/Winc-Plugins"`、`owner_id`、`repository_id`、`path = "plugins/sftp"`、`version` 与包含完整 `main.binaries` 的完整 `master` commit SHA，并按 `[[authors]]` 署名；PR SHALL 附 GitHub Actions 构建记录链接、Release 链接以及命令/权限/外部工具与校验结果。社区代码插件的下载 URL MUST 以本仓库 GitHub Release 开头，且 `main.binaries` 覆盖所有平台/架构；按 Registry 规则，社区代码插件仅在高于 0.4.0 的 Winc 市场显示。后续更新通过 PR 修改对应注册文件的 `version` 与 `commit`。

#### Scenario: 提交 Winc Registry
- **WHEN** 在 `DEEIX-AI/winc-registry` 添加注册文件 PR
- **THEN** 注册文件固定本仓库的 `path = "plugins/sftp"`、当前 `version` 与包含完整 `main.binaries` 的 commit，Registry 校验通过

#### Scenario: 同一仓库多插件
- **WHEN** 仓库后续新增其他插件并分别发布
- **THEN** 每个插件在 Registry 拥有独立注册文件，各自固定自己的 `path`/`version`/`commit`，不受其他插件发版影响
