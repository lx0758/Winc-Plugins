# sftp/configuration Specification

## Purpose

定义 SFTP 插件的配置文件发现、VS Code 兼容配置解析、多配置项（`context`）与字段映射、忽略规则以及凭据与敏感信息处理，确保用户可以直接复用现有 `sftp.json` 工作流与配置。插件不提供 profile 概念。

## Requirements

### Requirement: 配置文件发现与优先级
插件 SHALL 以当前项目根目录的 `.winc/sftp.json` 作为主配置文件；当它不存在时 SHALL 兼容读取项目根目录的 `.vscode/sftp.json` 且不修改该文件。两者都存在时 SHALL 以 `.winc/sftp.json` 为准。工作区内文件读取 SHALL 经 Winc 文件 API 完成并遵守 Winc 文件权限；本插件仅支持本地工作区，不支持 Winc SSH 远程工作区。

#### Scenario: 项目只存在 .winc/sftp.json
- **WHEN** 项目根目录存在 `.winc/sftp.json`
- **THEN** 插件加载该文件作为当前项目配置

#### Scenario: 项目只存在 .vscode/sftp.json
- **WHEN** 项目没有 `.winc/sftp.json` 但存在 `.vscode/sftp.json`
- **THEN** 插件只读加载 `.vscode/sftp.json` 并在状态中记录其来源

#### Scenario: 两种配置文件都存在
- **WHEN** 项目同时存在 `.winc/sftp.json` 与 `.vscode/sftp.json`
- **THEN** 插件使用 `.winc/sftp.json` 并忽略 `.vscode/sftp.json`

#### Scenario: 项目没有配置文件
- **WHEN** 项目根目录不存在任何受支持的配置文件
- **THEN** 插件将该工作区视为未配置，不显示 SFTP 侧栏视图、按钮或菜单

### Requirement: VS Code 兼容的基础与传输字段
插件 SHALL 解析 `name`、`context`、`protocol`（`sftp`/`ftp`/`local`）、`host`、`port`、`username`、`password`、`remotePath`、`filePerm`、`dirPerm`、`uploadOnSave`、`useTempFile`、`openSsh`、`downloadOnOpen`（布尔或 `"confirm"`）、`concurrency`、`connectTimeout` 与 `limitOpenFilesOnRemote`。

#### Scenario: 单配置对象
- **WHEN** 配置文件是包含 `host`、`username`、`remotePath` 的单个 JSON 对象
- **THEN** 插件将其解析为一个可用连接配置

#### Scenario: 多配置数组
- **WHEN** 配置文件是带 `name` 与 `context` 的多配置数组
- **THEN** 插件按每个条目的 `context` 映射到本地子目录，并把每个条目视为独立配置；多配置时可通过远程浏览器顶部的配置项选择器显式切换当前查看的配置

#### Scenario: 存在未知字段
- **WHEN** 配置中包含未识别的字段
- **THEN** 插件忽略未知字段继续工作，不因未知字段拒绝加载

### Requirement: SFTP 扩展字段
插件 SHALL 解析 `agent`、`privateKeyPath`、`passphrase`（字符串或 `true`）、`interactiveAuth`（布尔或字符串数组）、`algorithms`、`sshConfigPath`、`sshCustomParams` 与 `hop`（对象或数组），并仅对 SFTP 连接生效。

#### Scenario: 私钥与口令配置
- **WHEN** 配置包含 `privateKeyPath` 且 `passphrase` 为 `true`
- **THEN** 插件在连接前提示输入口令并使用该私钥认证

#### Scenario: SSH 配置覆盖
- **WHEN** `sshConfigPath` 指向的配置中匹配到当前 `host`
- **THEN** 插件按映射补充未显式设置的连接字段

### Requirement: FTP 与 FTPS 扩展字段
插件 SHALL 解析 `secure`（`false`、`true`、`"control"` 或 `"implicit"`）、`secureOptions` 与 `passive`，仅对 FTP/FTPS 连接生效；`protocol:"ftps"` SHALL 作为 `protocol:"ftp"` 且 `secure:true` 的别名。

#### Scenario: 隐式 FTPS
- **WHEN** 配置 `protocol:"ftp"`、`secure:"implicit"` 且 `port:990`
- **THEN** 插件以隐式 TLS 连接 FTP 服务器

#### Scenario: 控制通道 TLS
- **WHEN** 配置 `protocol:"ftp"` 与 `secure:"control"`
- **THEN** 插件仅对 FTP 控制通道使用 TLS，数据通道按服务器协商结果处理

#### Scenario: ftps 别名
- **WHEN** 配置 `protocol:"ftps"`
- **THEN** 插件按显式 FTPS（等价 `protocol:"ftp"` 且 `secure:true`）处理

### Requirement: 同步、忽略与浏览器字段
插件 SHALL 解析 `syncOption`（`delete`/`skipCreate`/`ignoreExisting`/`update`）、`ignore`、`ignoreFile`、`watcher`（`files` 为字符串/false/null，及 `autoUpload`/`autoDelete`）、`remoteTimeOffsetInHours`、`remoteExplorer.filesExclude` 与 `remoteExplorer.order`。

#### Scenario: 扩展字段生效
- **WHEN** 配置包含 `watcher`、`syncOption` 与 `ignore`
- **THEN** 插件按这些字段的值控制文件监听、同步选项与忽略行为

#### Scenario: watcher.files 为 false
- **WHEN** `watcher.files` 为 `false` 或 `null`
- **THEN** 插件不为该配置创建文件监听

### Requirement: 默认值与配置校验
插件 SHALL 应用与原插件一致的默认值：`protocol:"sftp"`、SFTP 端口 22、FTP 端口 21、`uploadOnSave:false`、`useTempFile:false`、`openSsh:false`、`downloadOnOpen:false`、`concurrency:4`、`connectTimeout:10000`（毫秒）、`remoteTimeOffsetInHours:0`、`interactiveAuth:false`、`secure:false`、`remoteExplorer.order:0`。缺少 `host`、`username` 或 `remotePath` 时 SHALL 报告可读的配置错误。

#### Scenario: 缺少必需字段
- **WHEN** 配置缺少 `host` 或 `username` 或 `remotePath`
- **THEN** 插件在使用连接前报告缺少的字段名称且不发起连接

#### Scenario: 默认端口
- **WHEN** 配置未填写 `port` 且 `protocol` 为 `sftp` 或 `ftp`
- **THEN** 插件分别使用 22 或 21 端口

### Requirement: 多配置项且不提供 Profile 概念
插件 SHALL 支持单个配置对象或配置对象数组；数组中的每个条目就是一个独立配置，通过 `context` 映射到本地目录，字段直接生效、没有 profile 覆盖合并层。插件 MUST NOT 支持 `profiles` 与 `defaultProfile`：旧配置中出现的这两个字段 SHALL 按未知字段忽略，不解析其内容也不改变任何连接字段；`ignore` 只使用该配置条目自己的数组。

#### Scenario: 旧配置包含 profiles/defaultProfile
- **WHEN** 配置对象包含 `profiles` 与 `defaultProfile` 字段
- **THEN** 插件忽略这两个字段，只使用该条目的顶层连接字段（如 `host`、`remotePath`、`ignore`），不提示 profile 选择

#### Scenario: 配置数组中的多个独立配置
- **WHEN** 配置是包含多个带 `context` 条目的数组
- **THEN** 每个条目独立解析为一份连接配置，按 `context` 路径匹配目标文件/目录；条目之间没有 profile 继承关系

### Requirement: 路径解析与外部引用
插件 SHALL 规范化 `remotePath`（去除 `./` 前缀）；`privateKeyPath` 与 `ignoreFile` 的相对路径 SHALL 相对于工作区根解析；`agent` 以 `$` 开头时 SHALL 展开同名环境变量。配置中的 `remote`（VS Code `remotefs.remote` 引用）不在支持范围，出现时 SHALL 报告明确错误。

#### Scenario: 相对私钥路径
- **WHEN** `privateKeyPath` 为 `.ssh/id_ed25519` 且工作区根为 `/work/app`
- **THEN** 插件按 `/work/app/.ssh/id_ed25519` 读取私钥

#### Scenario: agent 环境变量
- **WHEN** `agent` 为 `$SSH_AUTH_SOCK` 且该环境变量存在
- **THEN** 插件使用该环境变量值作为 agent 套接字路径

#### Scenario: 不支持的 remote 引用
- **WHEN** 配置包含 `remote` 字段引用外部远程设置
- **THEN** 插件报告该字段不受支持并提示改用直接连接字段

### Requirement: 配置生成与打开
插件 SHALL 提供 `SFTP: Config` 动作：当项目没有配置文件时创建带基本模板的 `.winc/sftp.json` 并打开；当配置已存在（包括 JSON 解析失败或内容损坏）时 MUST NOT 用模板覆盖，SHALL 打开实际存在的配置文件供用户编辑修复。

#### Scenario: 首次执行 SFTP: Config
- **WHEN** 用户在无配置的项目执行 `SFTP: Config`
- **THEN** 插件创建 `.winc/sftp.json` 模板并打开该文件

#### Scenario: 已有配置时执行 SFTP: Config
- **WHEN** 项目已存在配置文件且用户执行 `SFTP: Config`
- **THEN** 插件打开实际生效的配置文件

#### Scenario: 已有配置 JSON 损坏时执行 SFTP: Config
- **WHEN** `.winc/sftp.json` 或 `.vscode/sftp.json` 存在但内容不是合法 JSON
- **THEN** 插件保持原文件内容不变并打开该文件，不写入模板

### Requirement: 配置项选择与状态持久化
插件没有 `SFTP: Set Profile` 或 Profile 选择；远程浏览器顶部在存在多个配置项时 SHALL 显示配置项选择下拉（如 `0.debian`/`1.debian`），默认选中最近一次活动配置项或第一个配置项。通过配置文件夹右键菜单打开远程浏览器时 SHALL 选中该路径所属的配置。活动配置项与自动上传开关等状态 SHALL 仅持久化到用户本地数据目录中按工作区标识隔离的状态文件（`winc-sftp/state.json`），不得改写 `sftp.json` 或在项目内生成状态文件；切换配置项 SHALL 重置浏览器展开/缓存状态并刷新页面，且不破坏其他配置的连接缓存。

#### Scenario: 多配置切换查看
- **WHEN** 配置是多配置数组，用户在远程浏览器顶部下拉选择另一个配置
- **THEN** 远程浏览器切换显示该配置的远程根目录，且 `sftp.json` 与项目目录保持不变

#### Scenario: 从配置文件夹打开远程浏览器
- **WHEN** 用户右键 `b` 配置对应的文件夹并选择 `SFTP：远程浏览器`
- **THEN** 插件选中 `b` 配置并通过 `winc/showPage` 打开/聚焦远程浏览器

#### Scenario: 状态缺失
- **WHEN** 状态文件不存在或其中的活动配置项索引已失效
- **THEN** 插件回退到第一个配置项

### Requirement: 忽略规则
插件 SHALL 支持 `ignore` 与 `ignoreFile`，按相对 `context` 的 gitignore 风格模式与通配符匹配路径；被忽略的路径 MUST NOT 参与上传、下载、同步或文件监听触发的操作，显式的 Force Upload/Force Download 动作可以绕过忽略规则。

#### Scenario: 普通忽略
- **WHEN** `ignore` 包含 `/.git`、`*.log` 且这些文件发生变化
- **THEN** 上传、同步与监听操作跳过这些路径

#### Scenario: Force Upload 绕过忽略
- **WHEN** 用户执行 Force Upload 且目标路径命中忽略规则
- **THEN** 插件仍然上传该文件

#### Scenario: ignoreFile 规则
- **WHEN** 配置指定 `ignoreFile` 指向存在的忽略文件
- **THEN** 插件加载该文件中的忽略模式并合并到 `ignore`

### Requirement: 凭据与敏感信息
当配置缺少 `password`、`passphrase` 为 `true` 或服务器要求 `interactiveAuth` 时，插件 SHALL 通过 `winc/showInput`（密码场景设置 `password: true`）提示用户输入；输入值 SHALL 仅缓存在当前进程会话内，不得写入配置文件或日志。

#### Scenario: 配置缺少密码
- **WHEN** 当前配置需要密码但未配置 `password`
- **THEN** 插件在连接前弹出密码输入框并在当前会话中复用该输入

#### Scenario: 私钥口令为 true
- **WHEN** 配置 `passphrase` 为 `true`
- **THEN** 插件在加载私钥前弹出密码输入框

#### Scenario: 日志与错误不泄露凭据
- **WHEN** 插件输出调试日志或错误通知
- **THEN** 输出内容不包含密码、passphrase 或交互式认证回答

#### Scenario: interactiveAuth 数组
- **WHEN** `interactiveAuth` 是非空字符串数组
- **THEN** 插件按顺序自动回答服务器提示，不再逐一弹窗

### Requirement: 配置路径安全校验
插件 SHALL 在解析配置时拒绝包含控制字符（CR、LF、NUL、DEL）的 `host`、`remotePath`、`context` 与 `hop` 字段，并拒绝包含 `..` 路径段的 `remotePath` 与 `context`；`context` MUST 保持在本地工作区内。无效配置 MUST 报告明确错误且不建立连接或执行传输。

#### Scenario: 拒绝包含 .. 的 remotePath
- **WHEN** 配置的 `remotePath` 为 `/srv/../etc`
- **THEN** 插件报告配置错误且不连接服务器、不执行上传下载或同步

#### Scenario: 拒绝包含控制字符的 context
- **WHEN** 配置的 `context` 包含换行符或 NUL
- **THEN** 插件报告配置错误并不加载该配置

### Requirement: 跳板配置校验
`hop` 配置的 `host` SHALL 非空且不含控制字符，`port` MUST 在 1..=65535 范围内（越界报错而不是截断回绕），`interactiveAuth` 为数组时每个元素 MUST 为字符串；无效跳板配置 MUST 报告明确错误且不建立连接。

#### Scenario: 跳板端口越界
- **WHEN** `hop.port` 为 70000
- **THEN** 插件报告配置错误，不尝试连接跳板机

#### Scenario: 跳板交互认证数组含非字符串
- **WHEN** `hop.interactiveAuth` 包含数字或 null
- **THEN** 插件报告配置错误而不是静默丢弃该项
