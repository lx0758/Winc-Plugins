# sftp/connection Specification

## Purpose

定义 SFTP 插件与远程服务器建立连接的协议支持、认证方式、跳板连接、协议差异降级、超时保活与连接生命周期，覆盖 SFTP、FTP、FTPS 与兼容的本地后端。

## Requirements

### Requirement: 协议矩阵
插件 SHALL 支持 `protocol` 为 `sftp`、`ftp` 与 `local`；`ftp` 在 `secure` 为 `true`、`"control"` 或 `"implicit"` 时为 FTPS；`protocol:"ftps"` SHALL 等价于 `protocol:"ftp"` 且 `secure:true`；未知协议 SHALL 报告明确错误。默认端口为 SFTP 22、FTP 21、隐式 FTPS 通常为 990（由配置指定）。

#### Scenario: 使用 SFTP 连接
- **WHEN** 配置 `protocol` 为 `sftp` 或未填写
- **THEN** 插件通过 SSH/SFTP 连接 `host:port` 并完成认证

#### Scenario: 使用明文 FTP 连接
- **WHEN** 配置 `protocol:"ftp"` 且 `secure:false`
- **THEN** 插件以明文 FTP 连接服务器

#### Scenario: 使用 local 后端
- **WHEN** 配置 `protocol:"local"`
- **THEN** 插件以本地文件系统作为远程目标完成列表与传输，不建立网络连接

#### Scenario: 不支持的协议
- **WHEN** 配置 `protocol` 为 `sftp`、`ftp`、`ftps`、`local` 以外的值
- **THEN** 插件报告不支持的协议名称且不尝试连接

### Requirement: FTPS 加密模式与 TLS 选项
FTPS 的 `secure` SHALL 按如下语义生效：`true` 对控制与数据通道启用显式 TLS（AUTH TLS + PROT P）；`"control"` 仅对控制通道启用 TLS；`"implicit"` 使用隐式 TLS 建立连接；`secureOptions` SHALL 传递证书校验等 TLS 选项（至少支持 `rejectUnauthorized` 语义）。

#### Scenario: 显式 FTPS
- **WHEN** 配置 `protocol:"ftp"` 且 `secure:true`
- **THEN** 控制与数据通道均通过 TLS 传输

#### Scenario: 关闭证书校验
- **WHEN** `secureOptions.rejectUnauthorized` 为 `false`
- **THEN** 插件允许自签名或未受信任证书并记录已关闭校验的警告

#### Scenario: 证书校验失败
- **WHEN** TLS 握手时证书校验失败且未关闭校验
- **THEN** 插件中止连接并报告证书相关错误

### Requirement: FTP 被动模式与命令串行
插件 SHALL 在配置 `passive:true` 时使用被动模式；FTP/FTPS 控制通道命令 MUST 串行执行，同一连接上的有效传输并发 SHALL 为 1。

#### Scenario: 被动模式连接
- **WHEN** 配置 `passive:true` 且连接 FTP 服务器
- **THEN** 插件在登录后进入被动模式并使用 PASV/EPSV 建立数据连接

#### Scenario: FTP 并发被串行化
- **WHEN** 用户一次对 FTP 配置上传多个文件且 `concurrency` 大于 1
- **THEN** 插件仍按单连接串行执行这些控制通道与传输操作

### Requirement: SFTP 连接参数与保活
SFTP 连接 SHALL 使用 30 秒保活间隔与 2 次保活计数；`connectTimeout`（默认 10000 毫秒）控制连接超时，启用 `interactiveAuth` 时连接等待时间 SHALL 至少为 60 秒与 `connectTimeout` 的较大值；`limitOpenFilesOnRemote` 为数字时 SHALL 将同时打开的远程文件/目录句柄限制为该值（下限 127），为 `true` 时使用默认上限 222。

#### Scenario: 连接超时
- **WHEN** 在 `connectTimeout` 时间内无法建立连接
- **THEN** 插件终止尝试并提示连接超时

#### Scenario: 交互认证延长超时
- **WHEN** `interactiveAuth` 为 true 且 `connectTimeout` 小于 60000 毫秒
- **THEN** 插件使用至少 60 秒的连接等待时间

#### Scenario: 句柄上限
- **WHEN** `limitOpenFilesOnRemote` 为 150 且批量操作同时请求超过 150 个远程句柄
- **THEN** 插件排队多余请求，使同时打开的句柄数不超过 150

### Requirement: 认证方式
插件 SHALL 支持密码、私钥（`privateKeyPath` 与可选 `passphrase`）、`agent`、`interactiveAuth`（布尔为交互提问，字符串数组为预设回答）以及 SSH 配置辅助字段；同时配置 `agent` 与 `privateKeyPath` 时 SHALL 告警并按 `agent` 优先（忽略 `privateKeyPath`）。

#### Scenario: 私钥认证
- **WHEN** 配置提供 `privateKeyPath` 且无需口令或已提供正确口令
- **THEN** 插件使用该私钥完成 SSH 认证

#### Scenario: ssh-agent 与私钥冲突
- **WHEN** 配置同时包含 `agent` 与 `privateKeyPath`
- **THEN** 插件发出冲突警告并使用 agent 认证

#### Scenario: keyboard-interactive 多轮问答
- **WHEN** `interactiveAuth` 为 true 且服务器依次发出多个提示
- **THEN** 插件逐个通过密码输入框询问并按顺序提交回答

#### Scenario: 全部认证失败
- **WHEN** 配置的所有认证方式都无法通过服务器校验
- **THEN** 插件返回包含失败原因的错误通知且不无限重试

### Requirement: SSH 配置与终端参数
SFTP 连接 SHALL 从 `sshConfigPath`（默认 `~/.ssh/config`）中匹配 `Host` 区块，按 `hostname→host`、`port`、`user→username`、`identityfile→privateKeyPath`、`serveraliveinterval→keepalive`、`connecttimeout` 映射补充未显式配置的字段；`sshCustomParams` SHALL 仅用于「打开 SSH 终端」命令拼接额外参数。

#### Scenario: ssh config 补充主机信息
- **WHEN** `sshConfigPath` 的对应 Host 区块包含 `HostName`、`User` 与 `IdentityFile`，而配置未写这些字段
- **THEN** 插件使用这些值建立连接

#### Scenario: 显式配置优先
- **WHEN** 配置显式写了 `port` 而 ssh config 也定义了 `Port`
- **THEN** 插件使用配置中的端口

#### Scenario: sshCustomParams 仅用于终端
- **WHEN** 配置 `sshCustomParams` 为 `-o ServerAliveInterval=60`
- **THEN** 该参数只出现在「打开 SSH 终端」的 ssh 命令中，不改变插件内部连接参数

### Requirement: 跳板连接
插件 SHALL 支持 `hop` 对象（单级）或数组（多级）通过 SSH 通道转发连接目标服务器；必须仅用于 SFTP；每一跳的 `privateKeyPath` SHALL 相对上一跳的文件系统解析（第一跳相对本地）；跳板配置中 MUST NOT 做变量替换。

#### Scenario: 单级跳板
- **WHEN** 配置包含单个 `hop` 对象并指向目标主机
- **THEN** 插件先连接跳板机，再通过跳板连接到目标服务器

#### Scenario: 多级跳板
- **WHEN** 配置 `hop` 为跳板对象数组
- **THEN** 插件按数组顺序逐级建立连接并最终到达目标服务器

#### Scenario: 跳板上的私钥
- **WHEN** 第二跳配置的 `privateKeyPath` 指向跳板机上的文件
- **THEN** 插件通过第一跳的 SFTP 读取该私钥文件用于下一跳认证

### Requirement: 协议能力差异与降级
插件 SHALL 处理协议能力差异且不得导致整体传输失败：FTP 权限位通过 `SITE CHMOD <octal>` 设置，不支持时忽略并记录；FTP 列表来自 LIST 解析，无法解析的条目跳过；FTP 符号链接不支持时跳过并记录；SFTP 支持 `chmod`、时间戳设置与 OpenSSH `posix-rename@openssh.com` 原子上传；协议差异引起的降级 SHALL 写入日志。

#### Scenario: FTP 不支持权限位
- **WHEN** 在 FTP 连接上请求设置 `filePerm`，而服务器拒绝 `SITE CHMOD`
- **THEN** 传输继续完成并在日志中记录权限设置被忽略

#### Scenario: FTP 符号链接
- **WHEN** 在 FTP 上传或下载过程中遇到符号链接条目
- **THEN** 插件跳过该条目并记录 FTP 不支持符号链接

#### Scenario: SFTP 原子上传
- **WHEN** 通过 SFTP 使用 `useTempFile` 与 `openSsh` 上传文件
- **THEN** 插件使用 OpenSSH 原子重命名替换目标文件

### Requirement: 连接复用与生命周期
插件 SHALL 按连接信息身份缓存连接，并在断开后使缓存失效；连接断开后的下一次操作 SHALL 自动重连并向上层报告结果；配置保存修改相关连接字段 SHALL 使对应旧连接失效。

#### Scenario: 断开后重连
- **WHEN** 已建立的连接因服务器或网络断开，用户随后触发上传
- **THEN** 插件重新建立连接并完成上传，不要求用户手动重启插件

#### Scenario: 切换配置项
- **WHEN** 用户在远程浏览器切换到另一个配置项或使用另一个配置文件夹的操作
- **THEN** 插件使用该配置的独立连接身份与缓存，不影响其他配置已建立的连接

#### Scenario: 配置变更后失效
- **WHEN** 用户修改了某个配置的 `host` 并保存配置
- **THEN** 对应旧连接被关闭，下一次操作使用新 `host` 连接

### Requirement: 配置级测试连接与打开 SSH 终端
插件 SHALL 在具体配置对应的文件夹右键菜单提供「SFTP：测试连接」与「SFTP：打开 SSH 终端」，并基于右键路径所属配置解析连接参数；测试连接反馈本地化连接结果与服务器标识；打开 SSH 终端使用该配置的 `host`/`port`/`username`/`privateKeyPath`/`sshCustomParams` 通过 `winc/openTerminal` 启动 `ssh`。若该配置协议不是 SFTP（如 FTP/FTPS/local），打开 SSH 终端 MUST 弹出可理解的本地化错误通知且不打开终端。

#### Scenario: 测试连接成功
- **WHEN** 用户在配置文件夹右键执行测试连接且认证成功
- **THEN** 插件提示本地化连接成功消息（包含用户名与主机，括号内显示远程根目录条目数）

#### Scenario: 打开 SFTP 配置的 SSH 终端
- **WHEN** 用户对 SFTP 配置执行 `SFTP：打开 SSH 终端`
- **THEN** 插件在终端中启动指向该配置服务器的 SSH 命令

#### Scenario: 非 SFTP 配置打开 SSH 终端
- **WHEN** 用户对 FTP/FTPS/local 配置执行 `SFTP：打开 SSH 终端`
- **THEN** 插件显示“当前配置不是 SFTP 协议，无法打开 SSH 终端”的本地化错误通知，不启动终端

### Requirement: 算法覆盖
当 SFTP 配置提供 `algorithms` 时，插件 SHALL 按其中的 `kex`、`cipher`、`hmac` 与 `serverHostKey` 列表配置客户端算法；列表包含无法识别的算法名称时 SHALL 报告配置错误。

#### Scenario: 自定义算法列表
- **WHEN** 配置 `algorithms.cipher` 仅列出服务器支持的指定加密算法
- **THEN** 插件仅使用该列表中的算法协商连接

#### Scenario: 未知算法名称
- **WHEN** `algorithms` 中包含无法识别的算法名
- **THEN** 插件在连接前报告配置错误并指出未知算法

### Requirement: 错误分类与可读提示
插件 SHALL 区分并报告 DNS 解析失败、连接被拒绝、连接超时、认证失败、TLS 证书错误与配置错误；面向用户的通知 SHALL 使用简短本地化错误类别（如“无法连接服务器”“连接超时”“认证失败”），完整技术错误（含当前主机/路径等细节）写入Winc 插件输出（stderr）日志，且日志与通知 MUST NOT 包含密码等敏感值。

#### Scenario: 主机名无法解析
- **WHEN** `host` 无法解析
- **THEN** 通知显示本地化连接失败/无法连接服务器提示，完整解析错误写入Winc 插件输出（stderr）

#### Scenario: 认证被拒
- **WHEN** 服务器拒绝提供的凭据
- **THEN** 通知显示本地化“认证失败”且不显示密码内容

### Requirement: SSH 主机密钥校验与信任
每次 SFTP 连接（含每一跳 `hop`）SHALL 使用 `~/.ssh/known_hosts` 校验服务器主机密钥。未知主机密钥 MUST 显示 SHA-256 指纹并询问用户，仅在用户明确确认后写入 `known_hosts`；已记录密钥不匹配或解析失败 MUST 拒绝连接；后台任务（不允许交互提示）MUST NOT 自动信任未知密钥。

#### Scenario: 已知主机密钥通过
- **WHEN** 目标主机端口的主机密钥与 `known_hosts` 中记录一致
- **THEN** 连接正常继续认证

#### Scenario: 未知主机密钥需确认
- **WHEN** 目标主机端口的密钥不在 `known_hosts` 中且连接由用户动作发起
- **THEN** 插件显示主机、端口与 SHA-256 指纹并询问是否信任；用户确认后保存到 `known_hosts` 并继续，用户取消则不建立连接

#### Scenario: 主机密钥变化被拒绝
- **WHEN** 服务器返回的密钥与 `known_hosts` 中记录的同算法密钥不一致
- **THEN** 插件汇报 SSH 主机密钥校验失败并中止连接，不发送凭据

#### Scenario: 后台任务不自动信任未知密钥
- **WHEN** 自动上传或监听等后台任务首次连接未知主机且无法交互询问
- **THEN** 插件拒绝连接并记录错误，不写入 `known_hosts`

### Requirement: SSH 终端命令参数安全
「打开 SSH 终端」SHALL 仅接受合法主机名/IP 作为 `host`（MUST NOT 以 `-` 开头、MUST NOT 含空白、`@`、`/` 或控制字符）；`sshCustomParams` SHALL 仅包含受支持的 SSH 选项参数，MUST NOT 传递目的地、命令或可执行本地程序/加载外部配置与动态库的选项（包括 `ProxyCommand`、`LocalCommand`、`RemoteCommand`、`KnownHostsCommand`、`PermitLocalCommand`、`ProxyUseFdpass`、`Include`、`PKCS11Provider`、`SecurityKeyProvider`、`-F`、`-E`、`-S`、`-O`）。校验失败时 MUST 拒绝打开终端并提示错误。

#### Scenario: 安全参数正常打开
- **WHEN** `sshCustomParams` 为 `-o ServerAliveInterval=60 -4` 且 `host` 为 `example.com`
- **THEN** 插件打开标题为 SSH 的终端并传递校验后的参数

#### Scenario: 拒绝 ProxyCommand 注入
- **WHEN** 配置的 `sshCustomParams` 包含 `-oProxyCommand=...` 或 `-o "ProxyCommand=..."`
- **THEN** 插件拒绝打开终端并报告 SSH 配置包含不安全的选项或主机名

#### Scenario: 拒绝危险主机名
- **WHEN** 配置的 `host` 以 `-` 开头或包含空白、`@`
- **THEN** 插件拒绝打开终端且不启动 `ssh` 进程

### Requirement: FTP 控制连接断开自动重连
FTP/FTPS 控制连接在空闲或操作中被服务器关闭时，下一条操作 SHALL 丢弃失效连接、重新连接并重试该操作一次；重试仍失败时 SHALL 返回错误。

#### Scenario: 空闲断开后继续上传
- **WHEN** FTP 服务器关闭了空闲控制连接，随后用户上传文件
- **THEN** 插件自动重连并成功完成本次上传

#### Scenario: 重连仍失败
- **WHEN** 重连后同一操作仍因连接错误失败
- **THEN** 插件放弃本次操作并向用户报告失败

### Requirement: SSH 终端参数白名单
`sshCustomParams` 解析 SHALL 采用白名单：`-o` 仅允许明确列出的安全选项键（如超时、保活、压缩、认证方式偏好等），选项键 MUST 先去引号/空白并大小写归一化后精确匹配；`-I` 等加载库/凭据提供商选项与所有未列入白名单的短选项/长选项 MUST 拒绝，禁止非选项 token。含引号、反斜杠或控制字符导致解析歧义的形式 MUST 拒绝。

#### Scenario: 引号包裹的危险选项被拒绝
- **WHEN** `sshCustomParams` 为 `-o '"ProxyCommand" cmd'` 或包含 `"ProxyCommand=id"`
- **THEN** 插件拒绝打开 SSH 终端并报告不安全的 SSH 配置

#### Scenario: 加载库选项被拒绝
- **WHEN** `sshCustomParams` 包含 `-I`、`-o SmartcardDevice=...`、`-o PKCS11Provider=...` 或 `-o SecurityKeyProvider=...`
- **THEN** 插件拒绝打开 SSH 终端，不启动 `ssh` 进程

#### Scenario: 白名单内安全选项允许
- **WHEN** `sshCustomParams` 为 `-o ServerAliveInterval=30 -o ConnectTimeout=10 -4`
- **THEN** 插件校验通过并把这些参数传给 `ssh`
