# Spec Delta

## MODIFIED Requirements

### Requirement: 上传变更文件（全局遍历与单配置作用域）
插件 SHALL 提供 `SFTP：上传变更文件` 动作，存在两个入口且共用同一实现：
- **项目右键菜单（全局）**：遍历所有配置，对每个配置只检查其本地 `context` 目录范围内的 `git status --porcelain=v1 -uall -- <context>` 变更并上传到该配置对应的远程路径；
- **配置文件夹右键菜单（单配置）**：仅检查右键路径所属配置的本地 `context` 目录范围内的 Git 变更。
新增/修改文件执行上传，删除执行远程删除，并遵守忽略规则与配置映射；非 Git 工作区或 git 命令失败 SHALL 给出本地化错误通知并把技术细节写入Winc 插件输出（stderr）。

#### Scenario: 项目级上传变更文件遍历配置
- **WHEN** 多配置项目中有 `a`、`b` 两个 context，且两边本地目录都有 Git 变更，用户在项目菜单执行 `SFTP：上传变更文件`
- **THEN** 插件依次对 `a`、`b` 各自执行限定到其 context 目录的 git 状态检查，并把各自范围内的变更上传到对应配置的远程目录

#### Scenario: 文件夹级上传变更文件仅处理所属配置
- **WHEN** 用户右键 `a` 配置对应的文件夹并执行 `SFTP：上传变更文件`
- **THEN** 插件只检查并上传 `a` 的本地 context 目录范围内的 Git 变更，不处理 `b` 的变更

#### Scenario: 非 Git 工作区
- **WHEN** 工作区不是 Git 仓库且用户执行上传变更文件
- **THEN** 插件提示 git 检查失败且不执行上传

### Requirement: 传输与同步命令覆盖
插件 SHALL 提供以下动作并可在菜单、远程浏览器或命令面板调用；不提供 SFTP 命令页：上传/下载当前文件、当前文件夹、项目、文件、文件夹与对应 Force 变体，项目级与配置级上传变更文件，三种同步（项目菜单遍历所有配置，文件夹菜单限定所属配置），取消全部传输，切换/停用自动上传，刷新远程浏览器，以及在远程浏览器中删除远程项、创建远程文件与文件夹。旧版 profile 概念已移除。

#### Scenario: 通过命令页执行动作
- **WHEN** 用户通过 SFTP 菜单或动作触发“测试连接”或“上传 Git 变更文件”
- **THEN** 插件执行对应动作并显示本地化结果通知

#### Scenario: 通过远程浏览器执行管理动作
- **WHEN** 用户在远程浏览器选中项底部操作栏或头部按钮执行删除、新建文件/文件夹、刷新
- **THEN** 插件执行对应操作并更新远程树

### Requirement: 传输调试记录与相对路径显示
当插件调试日志开启时，所有上传、下载、Edit in Local 回写、目录列表、远程创建/删除、同步计划与汇总、符号链接处理 SHALL 写入调试日志；本地路径 MUST 使用工作区相对路径（多配置时包含 context 目录前缀，如 `0.debian/config.sh`），远程路径使用远程绝对路径。日志格式对上传与下载保持对称，例如 `uploaded 0.debian/config.sh -> /home/liux/server/config.sh (271 bytes)` 与 `downloaded /home/liux/server/config.sh -> 0.debian/config.sh (271 bytes)`；同步记录包含方向、传输/删除数量与 `uploaded/downloaded/deleted/failed` 汇总；凭据 MUST NOT 出现在传输日志中。

#### Scenario: 上传与下载日志
- **WHEN** 开启调试日志后上传并下载 `0.debian/config.sh`
- **THEN** Winc 插件输出（stderr）记录分别显示相对本地路径 `0.debian/config.sh` 与远程绝对路径 `/home/liux/server/config.sh`、字节数及 `upload ... ok/failed` 汇总，不出现本地绝对路径

#### Scenario: 同步汇总日志
- **WHEN** 开启调试日志后执行同步
- **THEN** 日志记录 `sync <方向>: N transfer(s), M deletion(s)` 与 `sync complete: uploaded X, downloaded Y, deleted Z, failed W`

#### Scenario: 错误详情仍在输出页
- **WHEN** 传输失败
- **THEN** 完整原始技术错误写入Winc 插件输出（stderr），通知仅显示本地化简短描述
