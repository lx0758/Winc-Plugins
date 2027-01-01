# AGENTS.md

本文件约束在本仓库中工作的所有 Agent。除根目录规则外，仍需遵守 Agent 自身的全局规则与各插件目录的文档。

## 提交代码授权（强制规则）

**未经用户在当次对话中明确确认，Agent MUST NOT 提交代码。**

- 不得执行 `git commit`（包括 `--amend`、`rebase`、`cherry-pick`、`merge` 等产生或改写提交的操作）；
- 不得执行 `git push`、创建/删除远端分支或任何向远程写入的操作；
- 只能修改工作区文件，等待用户检查确认；
- 用户要求“修复问题”“实现功能”“更新文档/测试/配置”“跟进反馈”等，默认**不包含**提交或推送授权；
- 只有用户明确说出“提交”“commit”“推送”“push”等授权时，才可执行对应操作；且一次授权只对应当前对话中的这批改动，不得延续到后续改动；
- 修改完成后应报告改动文件与摘要，询问用户是否提交，而不是自动提交。

## 发布授权（强制规则）

**未经用户在当次对话中明确授权，Agent MUST NOT 发布任何插件新版本，也不得执行任何会触发发布或对外登记的操作。**

以下行为全部属于“发布相关操作”，没有用户明确授权时一律禁止：

- 修改 `plugins/<name>/plugin.json` 的 `version` 字段，或修改 `Cargo.toml`/`Cargo.lock`/其他清单中的发布版本号；
- 在 `CHANGELOG.md` 中新增发布版本条目，或提交/推送任何会触发 `.github/workflows/<name>.yml` 发版 job 的版本变更；
- 创建、移动、删除或强制推送任何 Release tag（如 `sftp-v*`）；
- 创建或更新 GitHub Release、上传/替换 Release 资产、修改 `main.binaries`；
- 直接推送或改动 GitHub 上的 `master`/默认分支以触发发布；
- 向 `DEEIX-AI/winc-registry` 创建或更新收录 PR、向自己的 `winc-registry` fork 推送注册分支、修改/重新打开/评论 Registry PR 中的版本登记内容；
- 以任何方式绕过上述限制（包括 `workflow_dispatch` 触发发布、手动运行发布脚本、使用 `gh`/`git`/API 等）。

### 什么不算授权

- 用户要求“修复问题”“跟进 PR 反馈”“检查要素”“更新文档/测试”“建立 Spec 跟踪”等，默认**不包含**发布新版本的授权。
- 之前会话中曾授权过发布，不代表本次自动获得授权；必须针对本次发布重新得到明确许可。
- 不确定是否已授权时，停止并询问用户，说明拟发布的插件、版本号与将要执行的操作。

### 获得明确授权后

1. 先按项目技能 `.agents/skills/winc-plugin-release/SKILL.md` 执行发布与（若用户同时授权）Winc Registry PR 提交流程。
2. 授权范围仅限用户明确同意的部分：例如用户只授权发布 GitHub Release，则不得顺便创建/更新 Winc Registry PR；只授权更新 Registry PR，则不得改动版本或触发新 Release。
3. 发布前必须完成技能要求的测试与校验，并如实报告命令和结果。

## 项目约定

- 对话、文档、提交说明与 Spec 使用中文；OpenSpec 结构标题与 `SHALL`/`MUST` 关键词保持英文。
- 代码遵循 `plugins/<name>/` 目录规范；新增/修改行为按 OpenSpec 流程记录（见 `openspec/`）。
- Winc Registry 的提交规范与 PR 必备要素参考 `.agents/skills/winc-plugin-release/references/registry-pr-template.md`；只能由用户在授权后通过该技能手动执行。
- 不提交 `target/`、`.winc-bin/`、`dist/`、`release/` 等本地产物，不提交凭据或 `~/.ssh` 内容。
