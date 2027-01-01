---
name: winc-plugin-release
description: 发布本仓库 Winc 插件新版本并手动创建/更新 Winc Registry 收录 PR 的项目技能。仅在用户于当前对话明确授权发布（如“发布 sftp 0.1.2”“发版”“提交 Winc Registry PR”）时使用；普通修复、检查 PR、更新文档或建立 Spec 跟踪不应触发，也不构成发布授权。
---

# Winc 插件发布与 Registry PR

用于在**用户明确授权后**发布本仓库某个 Winc 插件的新版本，并在用户授权范围内手动创建或更新 `DEEIX-AI/winc-registry` 的收录 PR。CI 只负责构建与 GitHub Release，**不再自动创建或更新 Registry PR**。

## 0. 授权门禁（必须首先检查）

1. 确认当前对话中用户明确授权了本次发布操作，并确认范围：
   - 授权发布新版本（改版本号、push 触发构建/Release）？
   - 是否同时授权创建/更新 Winc Registry PR？
2. 若没有明确授权，**立即停止**，不要修改版本号、不要 push 版本提交、不要打 tag、不要创建 Release 或 PR；按根目录 `AGENTS.md` 向用户确认拟发布的插件、版本号和操作范围。
3. 用户只授权 Registry PR（不改版本）时，跳过第 1-3 节中的版本修改与发布步骤，直接从第 4 节处理已有 Release/tag。

## 1. 收集信息

- 确定插件目录：`plugins/<name>/`（当前仓库有 `plugins/sftp`，后续按目录扩展）。
- 读取 `plugins/<name>/plugin.json` 获取 `id`、`version`、`categories`、`permissions`、`contributes`；读取 `CHANGELOG.md`、`README.md`、`README.zh-CN.md` 与 `.github/workflows/<name>.yml`。
- 如需升版，先与用户确认目标版本号（SemVer；安全修复/行为修复至少升 patch，不擅自跳版本）。
- 确认 Release tag 名称为 `<name>-v<version>`（例如 `sftp-v0.1.1`），发布前检查远端不应已存在：
  ```bash
  git ls-remote --tags origin "refs/tags/<tag>"
  gh release view "<tag>" --repo lx0758/Winc-Plugins
  ```
  若 tag/Release 已存在：**停止**，绝不移动或覆盖已发布版本；与用户确认是否改为更高版本。

## 2. 版本修改与本地校验

只有获得发布授权后才做版本修改：

1. 更新 `plugins/<name>/plugin.json` 的 `version`；若插件有 `Cargo.toml`/`Cargo.lock` 等版本字段，一起保持一致。
2. 在 `CHANGELOG.md` 顶部新增该版本条目（中文、列出变更/安全修复）；同步必要的 README 文档。
3. 在插件目录运行项目校验（按插件类型选择；SFTP 插件示例）：
   ```bash
   cd plugins/sftp
   export PATH="$HOME/.cargo/bin:$PATH"
   python3 scripts/check-locales.py
   cargo fmt --check
   cargo test --locked
   cargo build --release --locked
   # 完整集成测试（按 README 安装 pyftpdlib/pyopenssl 到临时目录）
   python3 tests/integration_test.py
   /path/to/winc plugin check .
   ```
   也可使用仓库已有本地工具/临时目录；所有校验必须实际通过并记录结果。校验失败时停止，不提交发布。
4. 若改了行为，先按 OpenSpec 流程更新/建立对应 change 与 Spec，并运行 `openspec validate <change> --strict`。
5. 检查 `git status`、`git diff`；只提交本插件与发布相关文件，不提交本地产物（`target/`、`.winc-bin/`、`dist/`、`release/`）或无关插件改动。

## 3. 发布新版本（push 触发 CI）

1. 提交版本变更并推送到 `master`（例如 `release(sftp): 0.1.2`）。推送前再次确认用户授权仍未撤回。
2. `.github/workflows/<name>.yml` 的 push 路径监听 `plugins/<name>/plugin.json`，会触发 `test`、`build`（4 平台）、`macos` 与 `release`：
   - `release` 在 tag 不存在时运行 `plugins/<name>/scripts/update-binaries.py` 写入 `main.binaries`，生成带 `[skip ci]` 的自动提交并推回 `master`，随后在该提交上创建 tag 与 GitHub Release（上传各平台 ZIP）。
   - 该工作流**不会**创建 Winc Registry PR。
3. 监控运行直到结束：
   ```bash
   gh run list --repo lx0758/Winc-Plugins --workflow <name>.yml --limit 5 \
     --json databaseId,displayTitle,headSha,status,conclusion,event,url
   gh run watch <run-id> --repo lx0758/Winc-Plugins --exit-status
   ```
   - 若 `test`/`build`/`macos`/`release` 任一失败，停止并报告错误，不手动绕过构建产物。
   - 若 tag 已存在导致 release 跳过，停止并按第 1 节处理。
4. 核对发布结果：
   ```bash
   git fetch origin master
   git log --oneline origin/master -3   # 应看到 chore(<name>): update main.binaries for <tag> [skip ci]
   gh release view "<tag>" --repo lx0758/Winc-Plugins --json tagName,url,assets
   # tag 指向包含 main.binaries 的提交
   git ls-remote origin "refs/tags/<tag>" "refs/tags/<tag>^{}"
   ```
   - 记录 tag 提交 SHA（`pinned_commit`），从 `pinned_commit` 的 `plugin.json` 核对 `version` 与 `main.binaries` 各平台 URL、`sha256`、`size`。
   - 记录本次 GitHub Actions 运行链接（`run_url`）与 Release 链接；后续 PR 正文要用。

## 4. 创建或更新 Winc Registry PR（仅用户授权时）

仅在用户明确授权提交 Registry PR 时执行；否则跳到第 5 节报告发布结果并询问是否提交 PR。

1. 先阅读当前上游要求与模板（若网络可用）：
   - `https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.zh-CN.md`
   - `https://github.com/DEEIX-AI/winc-registry/blob/main/.github/pull_request_template.md`
   - `https://github.com/DEEIX-AI/winc-registry/blob/main/docs/publication.zh-CN.md`
2. 确认本机 `gh` 已登录且有 `repo` 权限：
   ```bash
   gh auth status
   ```
   CI secret `GHP_TOKEN` 已不再用于自动创建 PR；本地使用用户自己的 `gh` 登录会话即可。
3. 参考本技能 `references/registry-pr-template.md` 生成完整的 PR 正文文件（临时目录 `~/temp/opencode/<yyyyMMdd>_<name>-registry-pr/body.md`），包含：Summary 表格（Plugin / Before / After / Upstream commit 链接）、Review（commands、permissions、external tools、数据访问说明）、Checks（单元/集成/插件检查结果 + CI run 链接）、Release 链接以及 pinned commit 为 `main.binaries` 自动提交的说明。
4. 运行本技能自带脚本（不会自动被 CI 调用）：
   ```bash
   python3 .agents/skills/winc-plugin-release/scripts/publish-registry-pr.py \
     --plugin-dir plugins/<name> \
     --version "<version>" \
     --tag "<name>-v<version>" \
     --commit "<pinned_commit>" \
     --registry-repo DEEIX-AI/winc-registry \
     --source-repo lx0758/Winc-Plugins \
     --run-url "<run_url>" \
     --author-name "liux" --author-github "lx0758" \
     --body-file "<body.md 路径>"
   ```
   脚本行为：
   - 校验发布产物：目标 tag 必须指向 `--commit`，`main.binaries` 中所有资产必须存在于**非 Draft** GitHub Release、大小/SHA-256 一致且可下载；Draft 或缺失资产直接失败且不修改任何分支/PR；
   - 检查上游 `main` 是否已登记相同 `version`/`commit`（相同跳过；同版本不同 commit 报错要求升版）；
   - 检查其他分支是否已有修改同一 `plugins/<id>.toml` 的打开 PR（冲突则报错）；
   - fork/同步 `DEEIX-AI/winc-registry`，在分支 `plugin/<id>` 写入 `plugins/<id>.toml` 并推送；
   - 同分支已有打开 PR 时通过 REST 更新标题/正文；否则创建新 PR（PR 不知道元素时使用 `--body-file` 覆盖）。
5. 检查创建/更新结果：
   ```bash
   gh pr view <number> --repo DEEIX-AI/winc-registry \
     --json title,state,headRefOid,statusCheckRollup,url
   gh api repos/DEEIX-AI/winc-registry/pulls/<number>/files
   ```
   - 确认只新增/修改 `plugins/<id>.toml`，没有修改 `index.json`。
   - 来自 fork 的 PR 首次检查可能处于 `action_required`（需维护者批准 workflow）；向用户说明并报告 PR 链接，不要擅自找维护者或修改上游分支。
6. 向用户报告：插件版本、Release/tag/commit、PR 链接、CI 状态、遗留事项。

## 5. 禁止事项

- 未经授权不得执行任何第 0 节列出的发布/Registry 操作；不得用 `workflow_dispatch`、手动脚本、`gh release` 等绕过授权。
- 不得修改已存在的 tag/Release 或重写已发布版本历史；已发布版本不可变，必须升版本。
- 不得把凭据、token 或 `~/.ssh` 内容写入仓库、PR 或日志。
- 不得伪造检查结果；未执行的检查必须明确写“未执行”。
- 不负责自动提交 Registry PR：发布工作流只产生 Release；Registry PR 必须经过本技能在授权后手动执行。

## 项目参考

- 根目录 `README.md` / `README.zh-CN.md`：发布与 Registry 说明
- 根目录 `AGENTS.md`：发布授权规则
- 本技能 `references/registry-pr-template.md`：Registry PR 正文模板与要素清单
- 本技能 `scripts/publish-registry-pr.py`：手动创建/更新 Registry PR 的辅助脚本（含前置冲突检查）
