# Spec Delta

## ADDED Requirements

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
