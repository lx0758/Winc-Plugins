# Winc Plugins

个人维护的 [Winc](https://github.com/DEEIX-AI/Winc) 插件仓库，采用 Winc Registry 的多插件目录布局：每个插件是 `plugins/<目录名>/` 下的独立模块，拥有自己的清单、版本、依赖、文档、许可证、发布工作流与 Winc Registry 注册文件。新增插件不会影响其他插件的版本与发布节奏。

## 插件列表

| 插件 | ID | 目录 | 说明 |
| --- | --- | --- | --- |
| [SFTP](plugins/sftp/README.zh-CN.md) | `liux.sftp` | `plugins/sftp/` | 保存自动上传、上传/下载、目录同步、Git 变更上传、远程浏览器与 Diff，支持 SFTP、FTP、FTPS |

插件功能、配置、命令、权限、数据访问、测试与构建细节均以各插件目录下的 README 为准；本文件只描述仓库级约定。

## 仓库结构

```text
.
├── AGENTS.md                         # Agent 协作与发布授权规则
├── README.md / README.zh-CN.md       # 仓库总览（本文件）
├── .agents/skills/winc-plugin-release/ # 经授权后的发布与 Registry PR 项目技能
├── .github/workflows/<plugin>.yml    # 每个插件独立的 CI/发布工作流
├── openspec/                         # OpenSpec 主 Spec 与变更跟踪
└── plugins/
    └── <plugin>/                     # 一个独立 Winc 插件
        ├── plugin.json               # 插件清单（id、version、winc 版本、权限等）
        ├── README.md                 # 默认（英文）插件说明
        ├── README.zh-CN.md           # 可选本地化说明
        ├── CHANGELOG.md              # 版本变更记录
        ├── LICENSE                   # 插件独立许可证
        ├── locales/                  # 可选界面文案
        ├── src/、tests/、scripts/    # 代码插件的源码、测试与脚本（按语言而定）
        └── ...
```

约定：

- 每个插件目录自包含，插件引用的文件（图标、词条、脚本、许可证等）必须位于该目录内，不引用插件目录之外的文件。
- `plugin.json` 是插件版本与能力的唯一来源；`README.md` 说明功能、依赖、用法与数据访问，`CHANGELOG.md` 记录版本变化，`LICENSE` 声明该插件许可证。
- 所有插件遵循 [Winc 插件规范 v1](https://github.com/DEEIX-AI/winc-registry/blob/main/docs/plugins/README.zh-CN.md) 与 [Winc Registry 提交指南](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.zh-CN.md)。
- 代码插件需将完整源码放在本仓库对应插件目录内，由 GitHub Actions 从源码构建各平台二进制，并在 `main.binaries` 中登记 Release 资产 URL、SHA-256 与大小。
- 行为变更应通过 OpenSpec 记录到 `openspec/`，并在插件目录内提供对应测试与文档。

## 安装与使用

### 从 Winc 市场安装

插件收录到 [Winc Registry](https://github.com/DEEIX-AI/winc-registry) 后，可在 Winc 的插件市场中搜索插件名安装。各插件的最低 Winc 版本、支持的平台与社区代码插件的市场要求见该插件的 `plugin.json` 与 README。

### 从 Git 安装

在 Winc 的插件安装界面选择本仓库 `https://github.com/lx0758/Winc-Plugins`。Winc 按各插件的 `plugin.json` 定位插件目录，并通过 `main.binaries` 按本机平台下载对应 GitHub Release 的二进制压缩包，校验大小与 SHA-256 后解压。同一仓库的不同插件拥有各自独立的版本、tag 与 Release，可分别安装和更新。

### 开发加载

进入目标插件目录，按该插件 README 的说明构建本地产物，然后在 Winc 中通过「加载开发插件」选择对应的 `plugins/<plugin>/` 目录。各插件的构建与测试命令不同（例如 [SFTP 插件](plugins/sftp/README.zh-CN.md) 的 Rust/Cargo 构建、测试与 `Makefile`），不在仓库根部统一构建。

## 发布新版本

每个插件拥有独立的 `plugin.json` 版本、`CHANGELOG.md`、Release tag 命名空间 `<plugin>-v<version>`、工作流 `.github/workflows/<plugin>.yml` 与 Winc Registry 注册文件 `plugins/<plugin-id>.toml`（位于 `winc-registry` 仓库）。某个插件目录内容变化只需升该插件的版本，不影响其他插件。

典型发版流程（各插件 README 与工作流中有更详细的平台说明）：

1. 更新该插件的 `plugin.json` 的 `version`（以及适用的清单/依赖版本文件）和 `CHANGELOG.md`，提交并推送到 `master`。
2. 该插件的 `.github/workflows/<plugin>.yml` 监听 `plugins/<plugin>/plugin.json` 的变更，依次运行测试、各平台构建（代码插件生成对应平台 ZIP）与 `release`。
3. 当 `<plugin>-v<version>` tag 尚不存在时，`release` job 将各平台资产的 URL、SHA-256 与大小写入 `plugin.json` 的 `main.binaries`，以带 `[skip ci]` 的提交推回 `master`，随后在该自动提交上创建 tag `<plugin>-v<version>` 与 GitHub Release 并上传资产。
4. 因此 **tag 永远指向包含 `main.binaries` 的自动提交**；Winc Registry 注册文件中的 `commit` 使用该 tag 指向的提交 SHA。若该 tag 已存在，`release` 会跳过发布并提示先升版本；不要移动或覆盖已发布的 tag/Release。
5. 工作流使用内置 `github.token`，需要在仓库 **Settings → Actions → General → Workflow permissions** 允许 **Read and write permissions**（`release` job 显式申请 `contents: write`）；不需要 `GHP_TOKEN`。仅改文档/CI 的提交可加 `[skip ci]` 避免触发构建。

新增插件时：创建 `plugins/<plugin>/` 目录与清单/README/LICENSE/CHANGELOG，复制一份现有 `.github/workflows/<plugin>.yml` 作为模板并按注释替换插件路径、产物名与 tag 前缀，并把插件加入本文件顶部的插件列表。

### 发布授权（Agent 必读）

- 未经用户在当次对话中明确授权，Agent **不得**修改插件版本号、推送会触发发布的提交、创建 tag/Release、修改 `main.binaries`，也不得创建或更新 Winc Registry PR；详见根目录 [`AGENTS.md`](AGENTS.md)。
- CI 工作流只负责构建与创建 GitHub Release，**不会自动创建或更新 Winc Registry PR**。
- 获得授权后，按项目技能 [`.agents/skills/winc-plugin-release/SKILL.md`](.agents/skills/winc-plugin-release/SKILL.md) 执行发布及（若同时授权）手动提交 Registry PR。

## 提交到 Winc Registry

Winc Registry PR 需在用户明确授权后手动提交，使用项目技能 [`.agents/skills/winc-plugin-release/SKILL.md`](.agents/skills/winc-plugin-release/SKILL.md) 中随技能分发的脚本 `.agents/skills/winc-plugin-release/scripts/publish-registry-pr.py`：

- 使用本机已登录的 `gh`（`repo` 权限即可，不再需要 `GHP_TOKEN` secret）；
- 脚本会 fork/同步 `DEEIX-AI/winc-registry`，在分支 `plugin/<plugin-id>` 上写入或更新 `plugins/<plugin-id>.toml`，创建或更新 PR；
- 创建前检查上游已登记版本/commit、同版本不同 commit、其他分支修改同一注册文件的打开 PR，避免重复或覆盖已发布版本；
- PR 正文按技能中的 [`references/registry-pr-template.md`](.agents/skills/winc-plugin-release/references/registry-pr-template.md) 附上 Summary 表格、上游提交链接、审核要点（命令、权限、外部工具）与校验结果；
- PR 由 Registry 维护者审核并合并；来自 fork 的 PR 检查可能需要维护者批准 `workflow` 后才会运行。`index.json` 由 Registry 的 GitHub Actions 自动生成，不要手动修改。

注册文件通用模板（每个插件对应 `winc-registry` 仓库中的 `plugins/<plugin-id>.toml`，插件目录内 README 可给出该插件的具体示例）：

```toml
repository = "lx0758/Winc-Plugins"
owner_id = 9001145
repository_id = 1517953349
path = "plugins/<plugin>"
version = "<version>"
commit = "<包含 main.binaries 的完整 commit SHA>"
# 仅当插件清单未声明 categories 或为空时提供备选分类：
# categories = ["<category>"]

[[authors]]
name = "<author name>"
github = "<github username>"
```

## 许可证

各插件遵循各自目录下的 `LICENSE`，并在其 README 中列明第三方声明；不同插件可以采用不同许可证。
