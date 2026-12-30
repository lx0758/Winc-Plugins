# Winc Plugins

个人维护的 [Winc](https://github.com/DEEIX-AI/Winc) 插件仓库。插件放在 `plugins/<目录名>/` 下，符合 Winc Registry 的仓库规范。

## 插件

| 插件 | ID | 说明 |
| --- | --- | --- |
| [SFTP](plugins/sftp/README.zh-CN.md) | `liux.sftp` | 保存自动上传、上传/下载、目录同步、Git 变更上传、远程浏览器与 Diff，支持 SFTP、FTP、FTPS |

## 安装

- **Winc 市场**：收录到 [Winc Registry](https://github.com/DEEIX-AI/winc-registry) 后，可在 Winc 插件市场中搜索 `SFTP` 安装（本插件要求 Winc `>=0.4.1-nightly.4`；社区代码插件在高于 `0.4.0` 的市场显示）。
- **从 Git 安装**：在 Winc 的插件安装中选择仓库 `https://github.com/lx0758/Winc-Plugins`；插件清单中的 `main.binaries` 会按本机平台从本仓库 GitHub Release 下载对应二进制并校验 SHA-256。
- **开发加载**：先构建 `plugins/sftp` 的二进制，再在 Winc 中「加载开发插件」选择 `plugins/sftp` 目录，详见插件 [README](plugins/sftp/README.zh-CN.md)。

## 发布

每个插件有独立的 `plugin.json` 版本、`CHANGELOG.md`、tag 命名空间和工作流，互不影响：

- 插件目录：`plugins/<目录名>/`（当前只有 `plugins/sftp/`）
- 插件版本：各自 `plugins/<目录名>/plugin.json` 的 `version`
- Release tag：`<目录名>-v<版本>`，例如 `sftp-v0.1.0`；新插件使用 `<new-plugin>-v<version>`
- 工作流：当前 `.github/workflows/sftp.yml` 在 `master` 上只监听 `plugins/sftp/plugin.json`（发版改 version 时必然命中，普通源码/文档 push 不跑 6 平台构建），PR 监听 `plugins/sftp/**` 与相关脚本/工作流改动做校验构建，另支持 `workflow_dispatch` 手动触发；不再需要手动推 tag，并带有面向后续插件的详细注释（自动提交、自动打 tag、权限、ZIP 结构、Python heredoc 传参注意点等）。新增插件时复制一份 `<new-plugin>.yml` 并按注释替换路径与 tag 前缀。Linux/Windows 使用原生矩阵，macOS x64/arm64 合并到一个 `macos-latest` job 顺序交叉编译，避免等待两个稀缺的 ARM64 macOS runner
- Winc Registry：每个插件对应一份独立注册文件 `plugins/<插件 id>.toml`，各自记录 `path/version/commit`；同一仓库可让不同插件指向不同提交和不同 Release tag

发版某个插件时，只需更新该插件目录下的 `version`/`CHANGELOG.md` 并推送 `master`，**不需要手动打 tag**：

1. `test`、`build`、`macos` 构建该插件的六个平台 ZIP；
2. `release` 检查 `sftp-v<version>` 尚不存在后，运行 `update-binaries.py` 把 `main.binaries` 写入 `plugin.json`，生成带 `[skip ci]` 的自动提交并推回 `master`；
3. 在该自动提交上创建 tag `sftp-v<version>`，并创建 GitHub Release、上传 6 个 ZIP。

因此 **tag 永远指向包含 `main.binaries` 的自动提交**，Winc Registry 注册文件中的 `commit` 直接用该 tag 指向的提交 SHA 即可。如果 `sftp-v<version>` 已存在，`release` 会跳过并提示先升版本；仅改文档/CI 的提交可加 `[skip ci]`。Registry 对每个插件目录单独检查内容变化：某个插件目录内容改动才需要升它的版本，其他插件的版本不受影响。

## 提交到 Winc Registry

发布工作流在 `release` 成功后会自动运行 `registry-pr` job：使用 Repository secret `GHP_TOKEN` 调用 `.github/scripts/publish-registry-pr.py`，自动 fork/同步 `DEEIX-AI/winc-registry`，在分支 `plugin/liux.sftp` 上写入或更新 `plugins/liux.sftp.toml`，并向 `DEEIX-AI/winc-registry` 创建 PR；如果已有打开的同分支 PR 则原地更新。`GHP_TOKEN` 需要能推送自己的 `winc-registry` fork 并向上游提交 PR（通常为经典 PAT 的 `repo` 权限，或覆盖 fork 的 fine-grained PAT Contents + Pull requests 写权限）。创建 PR 前脚本会检查上游：同版本且同 commit 已收录则跳过；同版本但 commit 不同会报错要求先升版本；若同一注册文件已有其他分支的打开 PR 会明确报错避免重复。即使 tag 已存在（release 跳过发布），也可通过 `workflow_dispatch`（或包含 `plugin.json` 变化的 push）运行该 job 补齐/更新 PR。

`registry-pr` 自动生成的注册文件内容等价于下面模板（也可以手动提交）：

```toml
repository = "lx0758/Winc-Plugins"
owner_id = 9001145
repository_id = 1517953349
categories = ["tools"]
path = "plugins/sftp"
version = "0.1.0"
commit = "<包含 main.binaries 的完整 commit SHA>"

[[authors]]
name = "liux"
github = "lx0758"
```

- `path` 必须是 `plugins/sftp`；
- `commit` 要使用 master 上包含完整 `main.binaries` 的那次提交；
- 自动 PR 的正文会附上 Release 与 GitHub Actions 构建记录链接；手动提交时请同样附上；
- 后续更新社区插件通过 PR 修改 `version` 和 `commit`。

## 许可证

各插件遵循各自目录下的 `LICENSE`（SFTP 插件为 MIT）。
