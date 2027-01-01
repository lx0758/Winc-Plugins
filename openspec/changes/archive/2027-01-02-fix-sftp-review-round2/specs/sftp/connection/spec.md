# Spec Delta

## ADDED Requirements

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
