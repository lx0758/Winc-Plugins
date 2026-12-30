# sftp/transfer Specification

## Purpose

定义 SFTP 插件的核心传输能力：文件、文件夹与项目的上传下载、未保存内容读取、保存自动上传、文件监听、目录同步、上传 Git 变更、临时文件与原子上传、时间戳与权限位保留、符号链接、进度取消与并发控制。

## Requirements

### Requirement: 上传与下载路径映射
插件 SHALL 支持上传或下载当前文件、当前文件夹、整个项目、本地多选文件以及远程选中项；目标路径 SHALL 由本地路径相对 `context` 映射到 `remotePath` 下；文件夹操作 SHALL 递归处理其内容。`remotePath` 为 `.` 或 `./` 时指向登录目录或根目录按规范化结果处理。

#### Scenario: 上传当前文件
- **WHEN** 用户对 `context=app` 下的 `app/src/main.py` 执行上传，且 `remotePath=/var/www`
- **THEN** 文件被写入远程 `/var/www/src/main.py`

#### Scenario: 本地多选上传
- **WHEN** 用户在本地文件树多选若干文件后执行上传
- **THEN** 插件对每个所选文件执行上传并汇总结果

#### Scenario: 下载整个项目
- **WHEN** 用户下载整个项目且 `remotePath` 下存在嵌套目录
- **THEN** 插件递归下载远程目录树到本地 `context` 目录并跳过忽略项

#### Scenario: 上传 context 根目录本身
- **WHEN** 用户对某个 context 根目录（如 `0.debian`）执行上传且其 `remotePath` 为 `/home/liux/server`
- **THEN** context 根目录内的 `config.sh` 映射到远程 `/home/liux/server/config.sh`（而不是 `/home/liux/server/0.debian/config.sh`）

### Requirement: 工作区文件访问与未保存内容
插件 SHALL 通过 Winc 文件 API 读取待上传的本地工作区文件与写入下载文件，并遵守 Winc 文件权限；本插件仅支持本地工作区，不支持 Winc SSH 远程工作区。上传覆盖当前在编辑器中打开的文件时，SHALL 优先读取未保存的编辑缓冲区内容，使上传内容为最新版本且不强制保存或改动文档。

#### Scenario: 上传已修改未保存的文件
- **WHEN** 用户修改文件但未保存，然后执行上传当前文件
- **THEN** 插件上传编辑缓冲区中的最新内容，文档未保存状态保持不变

#### Scenario: 读取磁盘内容
- **WHEN** 待上传文件未在编辑器中打开或无未保存缓冲区
- **THEN** 插件读取工作区文件内容后上传

#### Scenario: 本地工作区上传
- **WHEN** 用户在本地工作区中使用插件上传文件
- **THEN** 插件经 Winc 文件 API 读取本地工作区文件并上传到 SFTP/FTP 目标

#### Scenario: Winc SSH 远程工作区
- **WHEN** 当前 Winc 工作区为 SSH 远程工作区
- **THEN** 插件不加载配置、不执行上传或下载，只提示仅支持本地工作区

### Requirement: 保存自动上传
当 `uploadOnSave` 为 true、插件在当前窗口已激活且处于可上传状态时，保存位于当前 `context` 内且未被忽略的文档 SHALL 自动上传该文件的最新已保存内容；不满足任一条件时 SHALL 静默跳过；若该文件正处于远程到本地的下载写入过程 SHALL 跳过以免回环。

#### Scenario: 保存触发上传
- **WHEN** 当前窗口 SFTP 已激活、`uploadOnSave` 为 true 且用户保存了映射范围内的文件
- **THEN** 插件在保存完成后将文件内容上传到对应远程路径

#### Scenario: 保存被忽略的文件
- **WHEN** 用户保存了命中 `ignore` 规则的文件
- **THEN** 插件不发起上传且不显示错误

#### Scenario: 未激活项目上的保存
- **WHEN** 用户在一个从未打开过 SFTP 视图或执行过 SFTP 动作的项目中保存文件
- **THEN** 插件进程未被启动，保存不触发上传

#### Scenario: 下载写入不触发回环上传
- **WHEN** 插件正在把远程文件下载写入本地且该文件被打开并保存
- **THEN** 自动上传任务跳过该文件

### Requirement: 文件监听
当插件进程处于驻留状态且配置了 `watcher` 时，插件 SHALL 通过 Winc 文件变化通知匹配 `watcher.files`，对变化做约 550 毫秒防抖后按 `autoUpload` 上传新建/修改的文件、按 `autoDelete` 删除远程对应文件；正在被插件下载写入的路径 SHALL 被跳过。该能力仅在 Winc 实际监视的工作区目录范围内生效。

#### Scenario: watcher 自动上传
- **WHEN** `watcher.files` 为 `dist/*.{js,css}`、`autoUpload` 为 true 且 `dist/app.js` 发生变化
- **THEN** 插件在防抖后自动上传该文件

#### Scenario: watcher 自动删除
- **WHEN** `watcher.autoDelete` 为 true 且匹配的本地文件被删除
- **THEN** 插件删除对应的远程文件

#### Scenario: 下载写入被排除
- **WHEN** watcher 收到插件自身下载写入产生的文件变化
- **THEN** 插件跳过该路径，不触发回环上传

#### Scenario: 变化不在监视范围
- **WHEN** 文件变化位于 Winc 未监视的目录或未被通知
- **THEN** 插件不发起 watcher 操作，用户仍可手动上传

### Requirement: 目录同步
插件 SHALL 提供 Local→Remote、Remote→Local 与双向同步；比较 SHALL 结合秒级修改时间（并应用 `remoteTimeOffsetInHours`）与文件大小；SHALL 遵守忽略规则与 `syncOption` 的 `delete`、`skipCreate`、`ignoreExisting`、`update`；双向模式下按较新一侧传输且不执行 `delete`；`delete` 生效前 SHALL 要求用户确认。

#### Scenario: Local→Remote 同步
- **WHEN** 用户执行 Local→Remote 同步且本地存在远程没有的新文件
- **THEN** 插件上传该新文件

#### Scenario: 双向同步取新
- **WHEN** 用户执行双向同步且同一路径本地较新、另一路径远程较新
- **THEN** 插件分别用较新一侧覆盖较旧一侧

#### Scenario: 删除确认
- **WHEN** 同步配置 `delete: true` 且目标侧存在多余文件
- **THEN** 插件先请求用户确认，取消时不删除任何文件

#### Scenario: skipCreate 与 ignoreExisting
- **WHEN** `syncOption.skipCreate` 为 true 或 `ignoreExisting` 为 true
- **THEN** 插件按配置跳过需要新建或已存在的目标文件

#### Scenario: update 与时间偏移
- **WHEN** `syncOption.update` 为 true 且 `remoteTimeOffsetInHours` 为 6，源侧文件修改时间不晚于目标侧
- **THEN** 插件按偏移校正后比较并跳过更新

### Requirement: 上传变更文件（全局遍历与单配置作用域）
插件 SHALL 提供 `SFTP：上传变更文件` 动作，存在两个入口且共用同一实现：
- **项目右键菜单（全局）**：遍历所有配置，对每个配置只检查其本地 `context` 目录范围内的 `git status --porcelain=v1 -uall -- <context>` 变更并上传到该配置对应的远程路径；
- **配置文件夹右键菜单（单配置）**：仅检查右键路径所属配置的本地 `context` 目录范围内的 Git 变更。
新增/修改文件执行上传，删除执行远程删除，并遵守忽略规则与配置映射；非 Git 工作区或 git 命令失败 SHALL 给出本地化错误通知并把技术细节写入「SFTP 输出」。

#### Scenario: 项目级上传变更文件遍历配置
- **WHEN** 多配置项目中有 `a`、`b` 两个 context，且两边本地目录都有 Git 变更，用户在项目菜单执行 `SFTP：上传变更文件`
- **THEN** 插件依次对 `a`、`b` 各自执行限定到其 context 目录的 git 状态检查，并把各自范围内的变更上传到对应配置的远程目录

#### Scenario: 文件夹级上传变更文件仅处理所属配置
- **WHEN** 用户右键 `a` 配置对应的文件夹并执行 `SFTP：上传变更文件`
- **THEN** 插件只检查并上传 `a` 的本地 context 目录范围内的 Git 变更，不处理 `b` 的变更

#### Scenario: 非 Git 工作区
- **WHEN** 工作区不是 Git 仓库且用户执行上传变更文件
- **THEN** 插件提示 git 检查失败且不执行上传

### Requirement: 临时文件、原子上传与权限位
当 `useTempFile` 为 true 时，上传 SHALL 先写入目标名加 `.new` 的临时文件再重命名；`openSsh` 为 true 且 SFTP 支持时 SHALL 使用 OpenSSH `posix-rename@openssh.com` 原子替换，否则先删除目标再重命名；`filePerm` 与 `dirPerm` 在协议支持时 SHALL 按八进制应用到新建文件与目录；SFTP 未配置权限位时 SHALL 尽量保留目标原有模式（目标不存在时回退源模式）。

#### Scenario: 临时文件上传
- **WHEN** `useTempFile` 为 true 且上传普通文件
- **THEN** 插件先写入 `<目标>.new`，完成后重命名为目标文件

#### Scenario: 设置权限位
- **WHEN** 配置 `filePerm: 644` 并通过 SFTP 上传新文件
- **THEN** 新建远程文件的权限被设置为 644

#### Scenario: 保留目标模式
- **WHEN** 通过 SFTP 覆盖一个权限为 600 的已有文件且未配置 `filePerm`
- **THEN** 上传后目标文件权限保持 600

### Requirement: 时间戳保留与时钟偏移
传输 SHALL 尽量保留源文件修改时间；SFTP 使用文件时间设置接口，FTP 使用 `MFMT` 扩展并在服务器不支持时告警一次后停止尝试；`remoteTimeOffsetInHours` SHALL 用于将远程时间换算为本地时间进行比较，不改变传输后目标文件的真实时间。

#### Scenario: 上传保留修改时间
- **WHEN** 通过 SFTP 上传本地文件
- **THEN** 远程文件修改时间与本地源文件一致（秒级）

#### Scenario: FTP 不支持 MFMT
- **WHEN** FTP 服务器不支持 `MFMT` 命令
- **THEN** 插件记录一次警告并继续完成传输

### Requirement: 符号链接处理
在 SFTP 与 local 目标之间传输符号链接时，插件 SHALL 通过读取链接目标并在目标侧创建符号链接来复制链接本身而非解引用内容，目标已存在同名链接时忽略；FTP 协议无符号链接能力时 SHALL 跳过并记录。

#### Scenario: 复制符号链接
- **WHEN** 本地目录包含指向 `../shared/a.txt` 的符号链接并通过 SFTP 上传
- **THEN** 远程创建指向同一目标的符号链接

#### Scenario: FTP 符号链接降级
- **WHEN** 通过 FTP 上传包含符号链接的目录
- **THEN** 插件跳过该链接并记录日志，其余文件继续传输

### Requirement: 并发与协议差异
SFTP 的并发传输数 SHALL 遵守 `concurrency`（默认 4）；FTP/FTPS 同一连接的有效并发 SHALL 为 1；SFTP 同时打开的远程句柄 SHALL 遵守 `limitOpenFilesOnRemote`；批量操作 SHALL 使用调度队列并限制并发。

#### Scenario: 并发上限
- **WHEN** 一次 SFTP 批量操作包含超过 `concurrency` 的文件且配置了并发上限
- **THEN** 同时进行的传输数不超过该上限

#### Scenario: FTP 串行传输
- **WHEN** 通过 FTP 一次上传多个文件
- **THEN** 插件逐个执行上传而不并行发送控制命令

### Requirement: 进度、通知、取消与失败汇总
插件 SHALL 为传输显示进度或进行中状态，支持通过「取消全部传输」动作清空待处理队列并中止正在传输的流或 FTP 传输（发送 ABOR），传输失败 SHALL 提供错误通知与成功/失败数量汇总。

#### Scenario: 取消传输
- **WHEN** 用户执行取消全部传输
- **THEN** 尚未开始的任务不再执行，正在进行的任务被中止且不写入目标文件

#### Scenario: 部分失败汇总
- **WHEN** 批量上传中部分文件失败
- **THEN** 插件继续处理其余文件，并在结束时报告成功与失败数量及失败原因

### Requirement: 避免静默覆盖与失败保护
插件 SHALL 在下载覆盖存在未保存本地修改的文档前提示或跳过；写入或上传失败时 SHALL 清理临时文件并保留原文件不被破坏，并向用户报告失败原因。

#### Scenario: 下载覆盖未保存文档
- **WHEN** 用户下载远程文件而本地同名文档存在未保存修改
- **THEN** 插件提示冲突并按用户选择跳过或覆盖，不静默丢弃修改

#### Scenario: 上传中断
- **WHEN** 上传过程中连接中断且启用了临时文件
- **THEN** 目标原文件保持不变，临时文件按能力清理，并报告失败

### Requirement: 传输与同步命令覆盖
插件 SHALL 提供以下动作并可在菜单、SFTP 命令页或命令面板调用：上传/下载当前文件、当前文件夹、项目、文件、文件夹与对应 Force 变体，项目级与配置级上传变更文件，三种同步（项目菜单遍历所有配置，文件夹菜单限定所属配置），取消全部传输，切换/停用自动上传，刷新远程浏览器，以及在远程浏览器中删除远程项、创建远程文件与文件夹。旧版 profile 概念已移除。

#### Scenario: 通过命令页执行动作
- **WHEN** 用户在 SFTP 命令页点击“测试连接”或“上传 Git 变更文件”
- **THEN** 插件执行对应动作并显示本地化结果通知

#### Scenario: 通过远程浏览器执行管理动作
- **WHEN** 用户在远程浏览器选中项底部操作栏或头部按钮执行删除、新建文件/文件夹、刷新
- **THEN** 插件执行对应操作并更新远程树


### Requirement: 传输调试记录与相对路径显示
当插件调试日志开启时，所有上传、下载、Edit in Local 回写、目录列表、远程创建/删除、同步计划与汇总、符号链接处理 SHALL 写入调试日志；本地路径 MUST 使用工作区相对路径（多配置时包含 context 目录前缀，如 `0.debian/config.sh`），远程路径使用远程绝对路径。日志格式对上传与下载保持对称，例如 `uploaded 0.debian/config.sh -> /home/liux/server/config.sh (271 bytes)` 与 `downloaded /home/liux/server/config.sh -> 0.debian/config.sh (271 bytes)`；同步记录包含方向、传输/删除数量与 `uploaded/downloaded/deleted/failed` 汇总；凭据 MUST NOT 出现在传输日志中。

#### Scenario: 上传与下载日志
- **WHEN** 开启调试日志后上传并下载 `0.debian/config.sh`
- **THEN** 「SFTP 输出」记录分别显示相对本地路径 `0.debian/config.sh` 与远程绝对路径 `/home/liux/server/config.sh`、字节数及 `upload ... ok/failed` 汇总，不出现本地绝对路径

#### Scenario: 同步汇总日志
- **WHEN** 开启调试日志后执行同步
- **THEN** 日志记录 `sync <方向>: N transfer(s), M deletion(s)` 与 `sync complete: uploaded X, downloaded Y, deleted Z, failed W`

#### Scenario: 错误详情仍在输出页
- **WHEN** 传输失败
- **THEN** 完整原始技术错误写入「SFTP 输出」，通知仅显示本地化简短描述
