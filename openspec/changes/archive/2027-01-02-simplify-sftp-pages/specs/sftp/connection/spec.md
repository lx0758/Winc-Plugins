# Spec Delta

## MODIFIED Requirements

### Requirement: 错误分类与可读提示
插件 SHALL 区分并报告 DNS 解析失败、连接被拒绝、连接超时、认证失败、TLS 证书错误与配置错误；面向用户的通知 SHALL 使用简短本地化错误类别（如“无法连接服务器”“连接超时”“认证失败”），完整技术错误（含当前主机/路径等细节）写入Winc 插件输出（stderr）日志，且日志与通知 MUST NOT 包含密码等敏感值。

#### Scenario: 主机名无法解析
- **WHEN** `host` 无法解析
- **THEN** 通知显示本地化连接失败/无法连接服务器提示，完整解析错误写入Winc 插件输出（stderr）

#### Scenario: 认证被拒
- **WHEN** 服务器拒绝提供的凭据
- **THEN** 通知显示本地化“认证失败”且不显示密码内容
