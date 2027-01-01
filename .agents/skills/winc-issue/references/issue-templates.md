# Winc Issue 正文模板

所有模板都要求 `###` 英文标题保持原样；正文用中文或英文均可。选项取自 Winc `.github/ISSUE_TEMPLATE/*.yml` 与 `.github/labels.json`。

## Bug report

- 标题：`[Bug]: <简短描述>`
- `gh --type`：`Bug`
- 必填：Area、Package、Platform、Version and system information、What happened?
- 可选：Screenshots or logs

```markdown
### Area

Plugins

### Package

Linux AppImage

### Platform

Linux (x86_64)

### Version and system information

Winc 0.4.401-nightly.1 (x86_64)
Linux 6.x, X11

### What happened?

1. ...
2. ...
3. ...

期望：
...

实际：
...

复现频率 / 补充说明：
...

### Screenshots or logs

_No response_

### Pre-submit checklist

- [x] I searched existing issues and pull requests.
- [x] I removed private code, file paths, and personal data from this report.
```

可选值：

- **Area**：`Editor`、`Vim mode`、`Syntax highlighting`、`Language servers`、`Formatting`、`Debugger`、`Search`、`Files / file tree`、`Markdown / preview`、`Git`、`Terminal`、`SSH remote / WSL`、`Plugins`、`AI`、`Interface / themes`、`Settings / shortcuts`、`Command line`、`Performance`、`Install / update`、`Other`
- **Package**：`macOS disk image (.dmg)`、`Homebrew`、`Linux AppImage`、`Linux deb`、`Linux rpm`、`Arch Linux (pacman)`、`Windows installer (.exe / NSIS)`、`Windows installer (.msi)`、`Windows portable (.zip)`、`winget`、`Scoop`、`Built from source`、`Other`
- **Platform**（单选）：`macOS (Apple silicon)`、`macOS (Intel)`、`Linux (x86_64)`、`Linux (ARM64)`、`Windows (x86_64)`、`Windows (ARM64)`

## Feature request

- 标题：`[Feature]: <简短描述>`
- `gh --type`：`Feature`
- 必填：Area、Platforms、Problem or use case、Proposed behavior
- 可选：Version

```markdown
### Area

Plugins

### Platforms

All platforms

### Version

0.4.408

### Problem or use case

想解决的问题、当前为什么难以做到、涉及哪些使用场景。尽量写成通用的能力缺口。

### Proposed behavior

期望行为、可能的接口/交互方案、已经考虑过的替代方案。若属于插件 API，说明现有替代方案为什么不够。

### Pre-submit checklist

- [x] I searched existing issues and pull requests.
- [x] This request is focused on one feature or improvement.
```

- **Platforms**（多选）：`All platforms`、`macOS`、`Linux`、`Windows`；多选用 `, ` 分隔，例如 `Windows, Linux`。
- **Area** 选项同 Bug report。

## Documentation

- 标题：`[Docs]: <简短描述>`
- `gh --type`：`Task`
- 必填：Location、What is missing, unclear, or outdated?
- 可选：Version

```markdown
### Location

`README.md#...` 或界面路径，例如 `Settings → Editor`

### Version

0.4.408

### What is missing, unclear, or outdated?

引用当前文字，说明缺失、不清楚或过时之处，并给出建议修改。
...

### Pre-submit checklist

- [x] I searched existing issues and pull requests.
- [x] I included the specific location of the text.
```

## 自动分流规则提醒

Winc 的 `.github/workflows/issue-triage.yml` 会读取：

- `### Area`（或 Docs 的 `### Location`）判断是否使用了表单；
- `### Platform` / `### Platforms` 映射 `platform:*` 与 `arch:*` 标签；
- 标题前缀 `[Bug]` / `[Feature]` / `[Docs]` 作为没有 issue type 时的兜底；
- 若无表单标题，自动评论并打 `status: needs template`；之后编辑正文补齐英文 headings 可移除该标签。
