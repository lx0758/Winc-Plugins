# Spec Delta

## ADDED Requirements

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
