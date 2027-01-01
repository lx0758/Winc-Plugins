---
name: winc-issue
description: 向 DEEIX-AI/Winc 提交 Bug、Feature 或 Docs issue，或审核/重写准备提交的 Winc issue。用户提到“给 Winc 提 issue”“报 Winc bug”“反馈 Winc 功能请求”“整理 issue 内容”“submit a Winc issue”“file a bug/feature request to Winc”时使用本技能。
---

# 向 Winc 提交 Issue

用于在 `DEEIX-AI/Winc` 上创建符合仓库模板和自动分流规则的 issue。Winc 禁止空白 issue，并且 `.github/workflows/issue-triage.yml` 会根据 issue 正文的表单标题设置类型和标签；直接用 `gh issue create` 写普通正文会被标记 `status: needs template`。因此必须保留 issue form 的英文标题结构。

## 先判断是否应该提 issue

- **安全漏洞**：不要公开提 issue。按 Winc `.github/SECURITY.md` 发送邮件到 `support@winc.si`。
- **使用问题、讨论、求助**：走 Winc README 里的 Telegram / QQ 群，不提 issue。
- **Bug / Feature / Docs**：继续下面的流程。
- 如果这是为后续 PR 准备的：Winc CONTRIBUTING 要求每个 PR 关联一个 issue，先创建或复用 issue。

## 提 issue 前的调研

1. 确认目标仓库是 `DEEIX-AI/Winc`，不要误提到 `DEEIX-AI/winc-plugins` 或其他仓库。
2. 先查重，包括已关闭 issue 与 PR：
   ```bash
   gh issue list --repo DEEIX-AI/Winc --state all --search '<关键词>' --limit 30 --json number,title,state,url
   gh search prs --repo DEEIX-AI/Winc '<关键词>' --limit 20 --json number,title,state,url
   ```
   查到已有 issue 时优先评论补充信息，不要重复创建。
3. 检查最新 Winc 是否已实现或已修复：可查看最新 release / `dev` 分支源码与能力说明。issue 的 `Version` 写用户实际使用的版本。
4. 判断需求是否符合 Winc 的取舍：
   - 维护者偏好通用、范围小、长期维护成本低的插件/宿主能力；
   - 过于个性化、需要大量新增 UI 热路径或协议负担的需求容易被 `/wontfix`；
   - 若是插件能力需求，写清通用场景、当前限制、替代方案，不要只围绕单个插件的特殊界面。

## 三类 issue 的固定结构

必须使用对应 issue form 的**英文小标题原文**（正文内容可以用中文），因为分流 workflow 靠这些标题提取 Area / Platform / Version 等答案。

- **Bug**：标题前缀 `[Bug]: `，类型 `Bug`，标题示例 `[Bug]: 修复某个崩溃`。
- **Feature**：标题前缀 `[Feature]: `，类型 `Feature`，标题示例 `[Feature]: 支持关闭插件页面`。
- **Docs**：标题前缀 `[Docs]: `，类型 `Task`，标题示例 `[Docs]: 修正某处说明`。

完整模板与可选项见 [`references/issue-templates.md`](references/issue-templates.md)，创建前先读取对应模板。

关键要求：

- `### Area` 后第一行必须是 form 中的有效 Area 选项（例如 `Plugins`、`Git`、`Editor`）。
- `### Platform`（Bug）或 `### Platforms`（Feature）后填写有效平台选项，多选用 `, ` 分隔。Bug 的写法如 `Windows (x86_64)`；Feature 可写 `All platforms` 或 `Windows, Linux`。
- `### Version` / `### Version and system information` 必填（Bug 必填），从 Winc `Settings → About` 复制或使用 `winc --version`。
- 不要在 `Area`、`Platform` 等字段中写额外说明，否则自动标签可能匹配失败；解释写到正文段落。
- Bug 必须包含可复现步骤、期望结果、实际结果，以及可选截图/日志路径；Feature 必须包含 Problem or use case 与 Proposed behavior；不要同时塞入多个无关需求。
- 移除私人路径、令牌、私有代码与个人信息；截图注意裁剪敏感内容。

## 创建 issue

推荐把正文写入临时文件，再通过 CLI 创建，避免 shell 转义破坏 Markdown。临时目录遵循当前环境约定，例如：

```bash
mkdir -p ~/temp/opencode/$(date +%Y%m%d)_winc-issue
# 写入 body.md 后：
gh issue create --repo DEEIX-AI/Winc \
  --title "[Bug]: 简短标题" \
  --body-file ~/temp/opencode/$(date +%Y%m%d)_winc-issue/body.md
```

外部贡献者**不要使用 `--type`**：`gh issue create` 会先创建 issue，再调用 GraphQL `UpdateIssueIssueType`；若无该权限，命令以错误退出且不打印 issue URL，但 issue 已经创建，盲目重试会产生重复 issue。保留 `[Bug]: ` / `[Feature]: ` / `[Docs]: ` 标题前缀即可，分流 workflow 会自动设置 `Bug` / `Feature` / `Task` 类型。

如果不慎使用了 `--type` 并看到 `does not have the correct permissions to execute UpdateIssueIssueType`，不要直接重试；先检查是否已创建：

```bash
gh issue list --repo DEEIX-AI/Winc --author @me --state all --limit 10 --json number,title,url,createdAt
```

确认未创建后再去掉 `--type` 重试。

如果 `gh` 不在 PATH 中，可使用本机已有的 `~/bin/gh`。需要附图时：

```bash
gh issue create ... --attach '/path/to/image.png#说明文字'
```

正文里可以用相对路径引用附件，或直接依赖 `--attach` 追加。

## 创建后验证

1. 记录命令输出的 issue URL。
2. 等待自动分流后检查类型与标签：
   ```bash
   gh issue view <number> --repo DEEIX-AI/Winc --json number,title,issueType,labels,url
   ```
3. 预期结果：
   - 类型为 `Bug` / `Feature` / `Task`；
   - 有对应的 `area:*`、`platform:*`、`arch:*` 标签（按表单答案）；
   - 不应出现 `status: needs template`。
4. 如果出现 `status: needs template`，说明正文没有保留模板标题或缺少 `### Area` / `### Location`：修改 `body.md` 保留英文 headings 后用 `gh issue edit <number> --body-file ...` 更新。
5. 最后只向用户汇报 issue 链接、类型、标签与摘要，不要泄露正文中的敏感信息。
