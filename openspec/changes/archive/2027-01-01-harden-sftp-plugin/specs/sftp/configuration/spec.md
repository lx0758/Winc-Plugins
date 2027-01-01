# Spec Delta

## MODIFIED Requirements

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
