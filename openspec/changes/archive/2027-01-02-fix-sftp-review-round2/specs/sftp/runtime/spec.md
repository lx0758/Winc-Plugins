# Spec Delta

## ADDED Requirements

### Requirement: 发布产物可用性校验
向 Winc Registry 提交或更新注册文件前，发布产物 MUST 满足：注册文件固定的 `commit` 与 tag 指向包含完整 `main.binaries` 的提交；`main.binaries` 中所有目标 URL 指向该仓库**非 Draft** GitHub Release 的可下载资产，且资产大小/SHA-256 与清单一致；`plugin.json` 版本与注册版本一致。任一条件不满足时 MUST NOT 更新 Registry PR。

#### Scenario: 缺失或 Draft Release 阻止更新 Registry PR
- **WHEN** 目标版本的 Release 处于 Draft 状态或资产返回 404
- **THEN** 插件发布/提交流程停止并报告 Release 不可用，不更新 Winc Registry 注册提交

#### Scenario: 版本与 main.binaries 一致
- **WHEN** 准备提交 Registry PR
- **THEN** 校验脚本确认 tag 指向的提交中 `plugin.json` 版本、`main.binaries` 六个平台资产与公开 Release 一致后再继续
