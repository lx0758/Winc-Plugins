# Spec Delta

## ADDED Requirements

### Requirement: SSH 主机密钥写入边界
插件 MUST NOT 自动修改 `~/.ssh/known_hosts`；仅当用户明确确认信任未知 SSH 主机密钥时 SHALL 将对应主机、端口与公钥追加写入 `known_hosts`。用户取消、密钥不匹配或后台非交互任务 MUST NOT 写入该文件；凭据仍 SHALL 仅保存在当前插件进程内存中，不写入配置文件或日志。

#### Scenario: 确认信任后写入
- **WHEN** 用户对未知 SSH 主机密钥选择“信任并保存”
- **THEN** 插件将该主机端口与密钥写入 `~/.ssh/known_hosts` 并继续连接

#### Scenario: 取消信任不写入
- **WHEN** 用户对未知 SSH 主机密钥选择取消或没有交互确认
- **THEN** 插件不修改 `~/.ssh/known_hosts` 且不建立连接

#### Scenario: 密钥不匹配不写入
- **WHEN** 服务器主机密钥与已记录密钥不一致
- **THEN** 插件保持 `known_hosts` 不变并拒绝连接
