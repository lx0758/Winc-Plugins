# Winc SFTP 插件

把 VS Code `sftp.json` 那套工作流带进 [Winc](https://github.com/DEEIX-AI/Winc) 的代码插件：保存自动上传、上传/下载、目录同步、上传 Git 变更、远程浏览器与 Diff，支持 **SFTP、FTP 与 FTPS**。

- 插件标识：`liux.sftp`
- 仅支持本地工作区（不支持 Winc SSH 远程工作区；远程工作区下运行时不启用并拒绝动作，菜单级开关待 Winc issue #3514）
- 要求：Winc `>=0.4.1-nightly.4`（需要 capabilities revision 48 的 `winc/showPage`），构建需 Rust 1.89+
- 配置：`.winc/sftp.json`（兼容 VS Code `sftp.json`），并只读回退 `.vscode/sftp.json`

## 功能

- **协议**：SFTP（SSH）、明文 FTP、FTPS（显式 `secure: true`、仅控制通道 `secure: "control"`、隐式 `secure: "implicit"`，也接受 `protocol: "ftps"` 别名），以及兼容的 `protocol: "local"`。
- **SFTP 认证**：密码、私钥+口令（字符串或 `true` 弹窗）、ssh-agent、keyboard-interactive（布尔或预设答案数组）、`~/.ssh/config`、`algorithms`、多级 `hop` 跳板（每跳私钥从上一跳文件系统读取）。
- **传输**：上传/下载当前文件、当前文件夹、整个项目、右键文件/文件夹、Force 变体、上传 Git 变更文件、保存自动上传、文件监听自动上传/删除、临时文件/原子上传、`filePerm`/`dirPerm`、时间戳与权限保留、符号链接复制、并发与取消；支持超过 16 MiB 的本地文件下载。
- **同步**：本地→远程、远程→本地、双向（文件夹菜单只同步所选文件夹）；按 mtime/大小比较并支持 `remoteTimeOffsetInHours`、`delete`（删除前确认）、`skipCreate`、`ignoreExisting`、`update`；类型冲突按方向替换目标侧。
- **远程浏览器**：按需打开的页面，使用 Winc 原生树形列表（对齐、目录缩进、键盘导航），支持目录懒加载、选中项底部操作栏、双击打开、拖拽上传、与本地 Diff、打开远程文件（Edit in Local 或只读 View Content；View Content 下载到系统缓存目录的临时文件并以只读方式在编辑器中打开，不写入工作区）、刷新、新建文件/文件夹与大目录分页。
- **轻量激活**：清单不声明 `main.documents`。未在项目中使用 SFTP 时不会启动进程；配置存在且使用后通过文件监听订阅驻留，并启用保存自动上传与监听；状态栏显示当前工作状态（空闲/上传中/下载中/同步中/删除中）。没有 `.winc/sftp.json` / `.vscode/sftp.json` 的项目不显示任何 SFTP 菜单入口。
- **设置项**：`debug`、`downloadWhenOpenInRemoteExplorer`。
- **日志**：通知与状态栏状态；错误/信息/传输日志写入 stderr，由 Winc 内置的「查看输出」只读标签（「SFTP」输出，带行号）展示，开启 `debug` 后写入详细连接与传输日志。

## 开发安装

```bash
cd plugins/sftp
./scripts/build.sh          # cargo build --release 并复制到 .winc-bin/winc-sftp
winc plugin check .          # 可选，需要 Winc CLI
```

然后在 Winc：**设置 → 插件 → 添加插件 → 加载开发插件**，选择 `plugins/sftp` 目录，启用并授权（文件访问、启动插件自身/`git`/`ssh`；无需终端查看权限）。

## 配置

执行 **SFTP：配置** 在项目里创建 `.winc/sftp.json`，示例：

```json
{
  "name": "Production",
  "protocol": "sftp",
  "host": "example.com",
  "port": 22,
  "username": "deploy",
  "privateKeyPath": "~/.ssh/id_ed25519",
  "remotePath": "/var/www/app",
  "uploadOnSave": true,
  "useTempFile": true,
  "openSsh": true,
  "ignore": [".git", ".winc", "node_modules", "*.log"],
  "watcher": {
    "files": "dist/*.{js,css}",
    "autoUpload": true,
    "autoDelete": false
  },
  "syncOption": {
    "delete": false,
    "skipCreate": false,
    "ignoreExisting": false,
    "update": true
  }
}
```

支持的 VS Code 兼容字段：`name`、`context`、`protocol`（`sftp`/`ftp`/`ftps`/`local`）、`host`、`port`、`username`、`password`、`remotePath`、`privateKeyPath`、`passphrase`、`agent`、`interactiveAuth`、`algorithms`、`sshConfigPath`、`sshCustomParams`、`hop`、`secure`（`false`/`true`/`"control"`/`"implicit"`）、`secureOptions`、`passive`、`filePerm`、`dirPerm`、`uploadOnSave`、`useTempFile`、`openSsh`、`downloadOnOpen`（`false`/`true`/`"confirm"`）、`ignore`、`ignoreFile`、`watcher`、`syncOption`、`remoteTimeOffsetInHours`、`remoteExplorer.filesExclude`、`concurrency`、`connectTimeout`、`limitOpenFilesOnRemote`。

- 默认值：SFTP 端口 22，FTP 端口 21（隐式 FTPS 990），并发 4（FTP 强制为 1），连接超时 10000ms，`remoteTimeOffsetInHours: 0`。
- 配置既可以是单个对象，也可以是数组；数组里每个条目就是一个独立配置，通过 `context` 对应本地目录；`context` 目录本身的内容直接映射到 `remotePath` 根（例如 `context: "./3.us-1/"` + `remotePath: "/home/ubuntu/server/"` 时，`./3.us-1/agent/a` 对应 `/home/ubuntu/server/agent/a`）。**不提供 `profiles` / `defaultProfile` 概念**，旧配置中的这两个字段按未知字段忽略；每个配置的字段覆盖规则不再有 profile 层。
- `privateKeyPath` 与 `ignoreFile` 相对工作区根解析；`agent` 以 `$` 开头时展开环境变量。
- VS Code 专有的 `remote`（remotefs 引用）字段会明确报错。

### 凭据

缺失密码、`passphrase: true`、交互式认证通过 Winc 输入框提示，并且只在当前插件进程内存中缓存，不写回 `sftp.json`、不出现在日志中。后台任务（自动上传/监听）如需从未输入过的凭据会直接报错说明，而不是弹窗。

### 权限

清单只申请最小权限：

- **文件访问 `scope: "all"`**：读写工作区文件，以及读取工作区外的私钥、`~/.ssh/config` 与绝对路径 `ignoreFile`；
- **进程权限（插件自身）**：覆盖 `main.command` 在 Unix 与 Windows 下的 `.winc-bin/winc-sftp` / `winc-sftp.exe`（Winc 启动主进程要求权限覆盖所有声明平台）；
- **进程权限 `git`**：声明用于「上传变更文件」在本机工作区直接执行 `git status` / 按需 `git rev-parse`；
- **进程权限 `ssh`**：仅用于「在终端中打开 SSH」通过 `winc/openTerminal` 启动 `ssh`（需要 Winc 已开启终端模块）；
- **不申请 `terminals` 权限**：插件只打开并控制自己创建的 SSH 终端，不通过 `winc/listTerminals` / `winc/pasteTerminalText` 读取或操作其他终端；该权限仅用于查看/粘贴窗口中所有终端，本插件不需要。

## 安全与数据完整性

- **SSH 主机密钥**：每次 SFTP 连接（包括 `hop` 跳板每一跳）都会对照 `~/.ssh/known_hosts` 校验服务器密钥；未知密钥会显示 SHA-256 指纹并询问是否信任，确认后才写入 `known_hosts`，已记录的密钥不匹配时拒绝连接。后台任务不会自动信任未知密钥。
- **远程路径安全**：服务器返回的文件名与远程路径会拒绝 `..`、路径分隔符与 NUL，避免下载、同步、缓存写入或删除逃出本地工作区。
- **SSH 终端参数（白名单）**：`host` 必须是合法主机名/IP（不能以 `-` 开头、不能含空白或 `@`）；`sshCustomParams` 只接受白名单 `-o` 选项（`ConnectTimeout`、`ConnectionAttempts`、`ServerAliveInterval`、`ServerAliveCountMax`、`TCPKeepAlive`、`Compression`、`PreferredAuthentications`、`PubkeyAuthentication`、`PasswordAuthentication`、`KbdInteractiveAuthentication`、`IdentitiesOnly`、`LogLevel`）与少量无危险短选项；引号/反斜杠绕过、`-I`、`SmartcardDevice`、`PKCS11Provider`、`SecurityKeyProvider`、`ProxyCommand`、`Include` 等一律拒绝。
- **配置路径校验**：`host`、`remotePath`、`context`、`hop` 拒绝控制字符，`remotePath`/`context` 拒绝 `..` 路径段；跳板端口须在 1..=65535，交互认证数组只能包含字符串。
- **始终排除敏感路径**：上传全部、上传文件夹、拖拽文件夹、同步、监听与上传 Git 变更始终跳过 `.git/`、`.winc/sftp.json` 与 `.vscode/sftp.json`（含嵌套目录中的同名配置），避免把可能含密码的配置文件发到服务器。
- **同步安全**：同步根目录或 Remote→Local 方向的远程列目录失败（包括权限拒绝与 `remotePath` 拼错）一律中止，不会当作空目录并删除本地文件；仅 Local→Remote/双向创建子目录时把明确不存在视为空。类型冲突只替换目标侧（Remote→Local 绝不删除远端文件），且冲突删除先于传输执行；`delete` 关闭时只做必要的目标侧替换。
- **下载与符号链接**：下载子文件夹严格按 `context` 相对路径读取远程对应目录；远程符号链接目标必须为不逃出同步根的相对路径，先在临时路径创建成功后再替换，失败保留已有本地文件；超过 16 MiB 的文件绕过 `winc/writeFile` 上限原子直写，且校验目标不逃出工作区/缓存根。
- **临时文件与 Git 变更**：临时上传使用同目录唯一临时名；`上传变更文件` 使用 `git status -z` 正确解析空格/引号/非 ASCII 路径；Git 中删除或重命名的旧文件会在确认后删除对应远程文件（默认取消，取消时保留远端文件，见下方说明）。
- **覆盖保护**：「编辑配置」遇到 JSON 写错的已有配置时只打开原文件供修复，不会用模板覆盖；远程新建文件/文件夹遇到同名目标会先询问，默认取消，不会静默清空已有文件。
- **编码保留**：只有磁盘内容为合法 UTF-8 文本时才使用编辑器未保存缓冲区；GBK、UTF-16 等非 UTF-8 文件始终上传磁盘原始字节，避免被转成 UTF-8。
- **连接健壮性**：FTP/FTPS 控制连接被服务器关闭后，下一条命令自动重连并重试一次；多配置时远程浏览器操作使用当前选中的配置。

## 激活与界面可见性

- 远程浏览器是**普通标签页**，不再提供侧栏图标按钮；在具体配置对应的文件夹（`context` 目录或其子目录）右键选择 **`SFTP：远程浏览器`**，插件通过 `winc/showPage` 打开并定位到该配置；
- 菜单全部使用 `when.projectFiles: [".winc/sftp.json", ".vscode/sftp.json"]` 门控，只在存在配置的项目中出现；清单不声明 `main.documents`，无关项目不会启动进程；
- **仅支持本地工作区**：Winc SSH 远程工作区下不加载配置、不显示状态栏、不注册文件监听，并拒绝所有动作；若页面被恢复/打开，仅显示本地工作区提示；待 Winc 支持插件清单级工作区条件后，再通过独立开关在清单层禁用；
- 在已配置项目里首次使用 SFTP 后，进程通过 `winc/watchFiles` 订阅（以及状态栏工作指示器）保持驻留，启用保存自动上传与监听；
- `winc/showPage` 自 Winc `v0.4.1-nightly.4`（capabilities revision 48）开始提供，因此清单最低版本为 `>=0.4.1-nightly.4`；不再兼容更旧的 Winc。

## 命令与交互

- **右键菜单**（仅配置存在时显示）：
  - **文件**：上传、下载、强制上传、强制下载、与远程对比（按文件所属配置解析）；
  - **文件夹**（按顺序）：`SFTP：上传`、`SFTP：上传变更`、`SFTP：下载`、`SFTP：本地同步到远程`、`SFTP：远程同步到本地`、`SFTP：本地远程双向同步`、`SFTP：测试连接`、`SFTP：远程浏览器`、`SFTP：打开 SSH 终端`（按右键路径所属配置解析；非 SFTP 配置打开 SSH 终端会弹出明确错误）；
  - **项目**（全局/遍历所有配置，按顺序）：`SFTP：上传全部`、`SFTP：上传全部变更`（遍历所有配置，每个配置只检查其本地 `context` 目录下的 Git 变更）、`SFTP：下载全部`、`SFTP：本地同步到远程`、`SFTP：远程同步到本地`、`SFTP：本地远程双向同步`、`SFTP：终止所有传输`、`SFTP：编辑配置`。
- **远程浏览器**（`page:liux.sftp.remote`，标签标题为「远程浏览器」，不带 `SFTP` 前缀）：从配置文件夹右键 `SFTP：远程浏览器` 打开；顶部多配置时提供配置项下拉、路径、刷新/上传/新建文件/新建文件夹；原生树形列表支持展开/折叠、选中与键盘导航；选中项在底部操作栏提供下载/打开/对比/删除（文件夹另可上传到此）；内联确认栏；拖拽本地文件到页面（上传到当前选中的文件夹或远程根目录）；大目录分页。
- **状态栏**：常驻工作状态指示器（空闲 / 上传中 / 下载中 / 同步中 / 删除中）；支持 `winc/showPage` 的版本点击可打开远程浏览器。已配置项目中进程通过文件监听订阅驻留。

### 与原 VS Code 插件的差异

- Winc 页面不支持逐行右键菜单，选中树节点后在底部操作栏执行对应动作。
- Winc 的输入框/选择面板/选文件/打开文件/Diff/终端/显示页面等对话框只在用户操作后的短时间内有效且会消耗该次交互。因此远程浏览器使用内联确认，并且每个动作最多弹一次对话框。
- 不支持 `remote`（VS Code `remotefs.remote` 引用）；不提供 `profiles` / `defaultProfile`（旧字段按未知字段忽略）。
- 仅支持 Winc 本地工作区；Winc SSH 远程工作区运行时不启用本插件（不加载配置、状态栏隐藏、不注册监听、动作拒绝，页面显示仅支持本地工作区的提示）；菜单级限制待 Winc issue #3514。
- FTP 不支持符号链接，`SITE CHMOD`/`MFMT` 为尽力而为，服务器拒绝时记录日志并降级。
- 含换行或 `..` 路径段的文件名会被拒绝或清理。
- `上传变更文件`（项目/文件夹菜单）除上传新增与修改外，还会在弹出确认并同意后删除 Git 删除项及重命名旧路径对应的远程文件；取消确认时不会删除任何远程文件。
- 远程浏览器下载文件夹时，符号链接目标若超出同步目录会被拒绝并保留已有本地文件。


### Makefile

```bash
make            # 构建当前宿主可构建的全部平台（Linux：linux + windows；macOS：macos + linux + windows）
make windows    # 只构建 Windows x64 -> .winc-bin/winc-sftp.exe、dist/windows-x64/winc-sftp.exe
make linux      # 只构建 Linux x64   -> .winc-bin/winc-sftp、dist/linux-x64/winc-sftp
make macos      # 构建 macOS x64 + arm64（macOS 上原生构建；在 Linux 上交叉需要 Apple SDK，通过 SDKROOT/DEVELOPER_DIR 指定）
make test       # cargo test
make check      # cargo check
make plugin-check
make clean
```

可覆盖变量，例如 `make windows ZIG=/path/to/zig`、`make PLATFORMS="linux windows"`。
`dist/` 存放各平台发布产物；`.winc-bin/` 存放开发加载插件目录时 Winc 使用的二进制。

## 测试

```bash
cd plugins/sftp
cargo test
```

端到端测试使用 Mock Winc JSON-RPC 宿主 + 本地 Paramiko SFTP 服务器 + pyftpdlib FTP/FTPS 服务器（明文、显式 FTPS、控制通道 FTPS）：

```bash
python3 -m pip install --target /tmp/sftp-test-deps pyftpdlib pyopenssl
PYTHONPATH=/tmp/sftp-test-deps python3 tests/integration_test.py
```

测试还依赖系统的 `paramiko`（或一并安装到该目录）、`openssl`（生成 FTPS 测试证书）与 `git`。

## 构建与发布

`scripts/build.sh` 构建当前平台 release 二进制并复制到 `.winc-bin/winc-sftp`（Windows 为 `.exe`）。在 Linux/macOS 上交叉编译 Windows x64 需安装 `zig` 与 `cargo-zigbuild`，然后运行 `./scripts/build-windows.sh`（即 `cargo zigbuild --release --target x86_64-pc-windows-gnu`）。`.winc-bin/`、`dist/`、`target/` 都是本地产物，不提交到仓库。

插件位于 `plugins/sftp/`，符合 Winc 插件仓库/市场目录规范。GitHub Actions 工作流（`.github/workflows/sftp.yml`）：

- **PR**：当 PR 修改 `plugins/sftp/**` 或相关 CI 脚本/工作流时，在 Ubuntu x64 上运行词条检查 `scripts/check-locales.py`、`cargo test --locked`、`cargo build --release --locked` 与 `winc plugin check`；构建矩阵在 Linux/Windows 原生 runner 上编译 4 个目标，macOS x64/arm64 合并到一个 `macos-latest` Apple Silicon runner 顺序交叉编译（避免等待两个稀缺 ARM64 runner），并为每个平台打包 `sftp-<platform>.zip`（ZIP 根目录直接是 `winc-sftp` / `winc-sftp.exe`，符合 Winc 解压到 `.winc-bin` 的格式）。
- **自动发版（无需手动打 tag，须经用户明确授权）**：在用户明确授权后，修改 `plugins/sftp/plugin.json` 的 `version`、更新 `CHANGELOG.md` 并推送 `master`。`master` 上的 push 只监听 `plugins/sftp/plugin.json`（普通源码/文档 push 不触发全量构建），因此版本变更会触发工作流并构建六个平台 ZIP；当 `sftp-v<version>` 尚不存在时，`release` job 运行 `plugins/sftp/scripts/update-binaries.py` 把各平台下载地址、SHA-256 与大小写入 `main.binaries`（URL 指向 `https://github.com/lx0758/Winc-Plugins/releases/download/sftp-v<version>/sftp-<platform>.zip`），以带 `[skip ci]` 的提交把 `plugin.json` 推回 `master`，然后在这笔自动提交上创建 tag `sftp-v<version>` 并创建 GitHub Release、上传六个 ZIP。因此 tag 始终指向包含 `main.binaries` 的提交；如果 tag 已存在则跳过 release 并提示先升版本。Winc 从 Git 安装/更新插件时会按本机平台下载对应 ZIP 并校验 SHA-256 后解压到 `.winc-bin/`。
- 自动提交 `plugin.json` 与自动打 tag 需要仓库开启 **Settings → Actions → General → Workflow permissions → Read and write permissions**；构建/发布使用内置 `github.token`。工作流只构建并创建 GitHub Release，**不会自动创建 Winc Registry PR**；经用户明确授权后，按项目技能 `.agents/skills/winc-plugin-release/SKILL.md` 手动运行随技能分发的脚本提交/更新 Registry PR（使用本机已登录的 `gh`，不再需要 `GHP_TOKEN` secret）。也可在本地下载 ZIP 后手动运行：
  `python3 plugins/sftp/scripts/update-binaries.py --tag sftp-v0.1.0 --dir <zip 所在目录> --repo lx0758/Winc-Plugins`。

### Winc Registry 登记

SFTP 插件在 Winc Registry 的注册文件为 `plugins/liux.sftp.toml`，由用户在授权后通过项目技能 `.agents/skills/winc-plugin-release/SKILL.md` 手动创建或更新（CI 不会自动提交 Registry PR）：

```toml
repository = "lx0758/Winc-Plugins"
owner_id = 9001145
repository_id = 1517953349
categories = ["tools"]
path = "plugins/sftp"
version = "<version>"
commit = "<包含 main.binaries 的完整 commit SHA>"

[[authors]]
name = "liux"
github = "lx0758"
```

- `path` 固定为 `plugins/sftp`；`version` 与 `plugin.json` 一致；
- `commit` 使用 `sftp-v<version>` tag 指向的包含完整 `main.binaries` 的提交 SHA；
- Registry 对每个插件目录单独检查内容变化：仅 `plugins/sftp/` 改动才需升 SFTP 版本，其他插件不受影响。

## 数据访问

本插件只读写当前工作区与所配置的远程服务器（SFTP/FTP/FTPS）中的文件。它会读取 SFTP 配置（`.winc/sftp.json` / `.vscode/sftp.json`）、可选的私钥 / SSH 配置文件以及你输入的凭据；凭据仅保存在当前插件进程内存中，不写入磁盘或日志。仅在你确认信任未知 SSH 主机密钥时写入 `~/.ssh/known_hosts`。仅在你明确执行「上传 Git 变更」或「在终端中打开 SSH」时启动 `git` / `ssh`。不收集遥测，也不向其他外部服务发送数据。

## 许可证与第三方声明

本插件采用 MIT 许可证（见 `LICENSE`）。内含：

- `crates/winc-plugin` —— MIT，Copyright (c) 2026 DEEIX-AI（见 `crates/winc-plugin/LICENSE-WINC-PLUGINS`）
- `vendor/suppaftp`（已打补丁新增 `into_secure_control_only`）—— MIT OR Apache-2.0，Copyright (c) 2015 The rust-ftp Developers / Christian Visintin（见 `vendor/suppaftp/LICENSE-MIT`、`LICENSE-APACHE`）
