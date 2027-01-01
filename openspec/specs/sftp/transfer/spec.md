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
插件 SHALL 通过 Winc 文件 API 读取待上传的本地工作区文件与写入下载文件，并遵守 Winc 文件权限；本插件仅支持本地工作区，不支持 Winc SSH 远程工作区。上传覆盖当前在编辑器中打开的文件时，仅当磁盘内容为合法 UTF-8 文本时 SHALL 优先读取未保存的编辑缓冲区；非 UTF-8 文件 SHALL 上传磁盘原始字节且不强制保存或改动文档。

#### Scenario: 上传已修改未保存的文件
- **WHEN** 用户修改一个 UTF-8 文件但未保存，然后执行上传当前文件
- **THEN** 插件上传编辑缓冲区中的最新内容，文档未保存状态保持不变

#### Scenario: 读取磁盘内容
- **WHEN** 待上传文件未在编辑器中打开或无未保存缓冲区
- **THEN** 插件读取工作区文件内容后上传

#### Scenario: 非 UTF-8 文件使用磁盘字节
- **WHEN** 一个 GBK 或 UTF-16 文件在编辑器中有未保存文本覆盖层并被上传
- **THEN** 插件忽略文本覆盖层并上传磁盘原始字节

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
插件 SHALL 提供 Local→Remote、Remote→Local 与双向同步；比较 SHALL 结合秒级修改时间（并应用 `remoteTimeOffsetInHours`）与文件大小；SHALL 遵守忽略规则与 `syncOption` 的 `delete`、`skipCreate`、`ignoreExisting`、`update`；双向模式下按较新一侧传输且不执行 `delete`；`delete` 生效前 SHALL 要求用户确认。远程目录列举失败时 MUST 中止同步，仅明确的目录不存在错误 SHALL 视为空目录。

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

#### Scenario: 远程列目录失败中止同步
- **WHEN** Remote→Local 同步开启 `delete` 且远程目录因权限或连接错误无法列举
- **THEN** 同步报错中止，不把该目录当作空目录，也不删除本地任何文件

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

### Requirement: 临时文件、原子上传与权限位
当 `useTempFile` 为 true 时，上传 SHALL 先写入目标同目录的唯一临时文件（不与已有远程文件冲突）再重命名，失败时清理临时文件；`openSsh` 为 true 且 SFTP 支持时 SHALL 使用 OpenSSH `posix-rename@openssh.com` 原子替换，服务器不支持该扩展时 SHALL 回退为先删除目标再重命名而不是让上传失败；`filePerm` 与 `dirPerm` 在协议支持时 SHALL 按八进制应用到新建文件与目录；SFTP 未配置权限位时 SHALL 尽量保留目标原有模式（目标不存在时回退源模式）。

#### Scenario: 临时文件上传
- **WHEN** `useTempFile` 为 true 且上传普通文件
- **THEN** 插件先写入目标同目录的唯一临时文件，完成后重命名为目标文件，且不覆盖已有 `*.new` 文件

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

### Requirement: 受保护路径始终排除
上传全部、文件夹与拖拽上传、同步、文件监听与 Git 变更上传 SHALL 始终排除 `.git`（任意层级目录段）、`.winc/sftp.json` 与 `.vscode/sftp.json`（含嵌套副本），即使配置的忽略规则为空或执行 Force 上传；这些路径 MUST NOT 被上传到远程，也 MUST NOT 被同步覆盖本地文件。

#### Scenario: 上传全部不发送配置与 .git
- **WHEN** 项目包含 `.git/`、`.winc/sftp.json` 与 `.vscode/sftp.json`，用户执行上传全部或上传项目
- **THEN** 这些路径不出现在远程目标中，普通业务文件仍正常上传

#### Scenario: Git 变更上传排除配置
- **WHEN** `.winc/sftp.json` 处于 Git 未跟踪或已修改状态且用户执行上传变更文件
- **THEN** 插件跳过该配置文件，不上传它

#### Scenario: 拖拽文件夹排除受保护路径
- **WHEN** 用户拖拽包含 `.git/` 与 `.vscode/sftp.json` 的本地文件夹到远程浏览器
- **THEN** 插件跳过受保护路径并上传其余内容

### Requirement: 远程路径与条目名称安全校验
插件 MUST 校验来自远程服务器的条目名称与远程相对路径：拒绝空名称、`.`、`..`、包含 `/` 或 `\\` 的名称以及含 `..` 段的路径。下载、递归下载、同步规划与执行、递归删除、Diff、远程打开与只读缓存路径 MUST 在写入或删除本地/远程目标前完成校验；不安全条目 MUST 导致操作失败或被过滤，MUST NOT 访问工作区外的本地路径。

#### Scenario: 恶意远端文件名无法逃逸工作区
- **WHEN** SFTP 服务器在目录列表中返回名称 `../evil.txt`
- **THEN** 远程浏览器不显示该条目，下载该目录时操作报错且不在工作区外创建文件

#### Scenario: 同步中止于不安全条目
- **WHEN** 同步规划读取到包含 `..` 的远程条目名称
- **THEN** 同步返回错误并且不写入或删除任何本地文件

### Requirement: 同步列目录失败中止
目录同步在列举本地或远程目录失败时 MUST 中止并报告错误，仅当错误明确表示目录不存在时 SHALL 将该目录视为空目录。递归删除远端目录时列举失败 MUST 向上传播错误，不得按空目录继续删除。

#### Scenario: 远程无权限导致同步中止
- **WHEN** `syncOption.delete` 为 true 且远程子目录因权限不足无法列举
- **THEN** 同步中止并报告错误，本地对应目录中的文件不被删除

#### Scenario: 远程目录尚不存在
- **WHEN** 本地存在新目录而远程对应目录不存在（明确的不存在错误）
- **THEN** 同步将该远程目录视为空并继续规划创建/上传

### Requirement: 非 UTF-8 文件上传保留原始字节
上传本地文件时，仅当磁盘文件是合法 UTF-8 文本（不含 NUL 字节）时才 SHALL 使用编辑器未保存缓冲区；对 GBK、UTF-16、二进制或其他非 UTF-8 文件，插件 MUST 上传磁盘原始字节，不得将编辑器文本按 UTF-8 重新编码后覆盖远程内容。

#### Scenario: GBK 文件自动上传
- **WHEN** 本地 GBK 文件在编辑器中打开并存在未保存文本覆盖层，用户执行上传当前文件
- **THEN** 远程文件字节与本地磁盘原始 GBK 字节完全一致

#### Scenario: UTF-16 文件自动上传
- **WHEN** 本地 UTF-16LE（带 BOM）文件被上传
- **THEN** 远程文件保留相同 BOM 与 UTF-16 字节序列

### Requirement: 下载文件夹相对路径映射
下载 `context` 内子文件夹时，递归下载 SHALL 把该文件夹相对 `context` 的路径作为 `rel_dir` 继续传递，远程文件路径 MUST 按该相对路径从 `remotePath` 根映射（例如下载 `src` 时读取 `/src/...` 而非远程根同名文件）；本地写入、忽略规则与日志路径 SHALL 使用同一 context 相对路径。

#### Scenario: 下载子文件夹读取正确远程路径
- **WHEN** 远程根存在 `/index.html`、`/src/index.html` 且两者内容不同，用户下载本地 `src` 文件夹
- **THEN** 本地 `src/index.html` 写入远程 `/src/index.html` 的内容，本地工作区根目录的 `index.html` 不受影响

#### Scenario: 下载子文件夹遵守忽略规则
- **WHEN** 忽略规则包含 `src/secret.txt` 且用户下载 `src` 文件夹
- **THEN** 远程 `src/secret.txt` 不被下载

### Requirement: 同步列出远程目录失败处理
同步根目录（配置的 `remotePath`）列举失败 MUST 中止同步并报错，MUST NOT 视为空目录；`RemoteToLocal` 方向任何远程目录列举失败 MUST 中止且 MUST NOT 计划删除本地文件。仅 `LocalToRemote`/`Both` 为创建而检查子目录时，明确的“目录不存在”错误可视为空目录；FTP `550` 权限拒绝 MUST NOT 当作目录不存在。

#### Scenario: 拼错 remotePath 中止同步
- **WHEN** 配置的 `remotePath` 拼错且用户执行 `RemoteToLocal` 同步并开启 `delete`
- **THEN** 同步报错中止，本地文件一个也不删除

#### Scenario: FTP 550 权限拒绝不删除本地文件
- **WHEN** FTP 服务器以 `550 Permission denied` 回复远程目录列举且同步开启 `delete`
- **THEN** 同步报错中止，不把该目录当作空目录，不删除本地文件

#### Scenario: 本地新子目录首次上传
- **WHEN** 用户执行 `LocalToRemote` 同步且本地存在远程尚未创建的 `src/assets` 目录
- **THEN** 同步将该远程目录视为尚不存在并继续创建与上传

### Requirement: 文件夹级同步作用域
通过文件夹菜单执行同步时，插件 SHALL 仅同步右键所选文件夹（相对所属 `context` 的子树），MUST NOT 处理同一配置中其他目录；通过项目菜单同步 SHALL 遍历所有配置并同步各自完整 `context`。

#### Scenario: 仅同步所选子文件夹
- **WHEN** 配置的 `context` 下有 `a/`、`b/` 两个子目录，用户右键 `a` 执行同步
- **THEN** 仅 `a` 子树发生上传/下载/删除，`b` 保持不变

#### Scenario: 项目级同步遍历配置
- **WHEN** 多配置项目通过项目菜单执行同步
- **THEN** 每个配置的完整 `context` 都参与同步

### Requirement: 同步类型冲突按方向处理
同步遇到同名文件/目录类型冲突时 SHALL 按方向只替换目标侧：`LocalToRemote` 只删除远端冲突目标并上传本地源；`RemoteToLocal` 只删除本地冲突目标并下载远端源，MUST NOT 删除远端文件；`Both` 按较新一侧替换另一侧；冲突删除 MUST 在对应传输之前执行，且 `delete` 关闭时 MUST NOT 删除非替换目标以外的条目。

#### Scenario: 远端到本地目录与文件冲突
- **WHEN** 本地存在目录 `foo`、远程存在文件 `foo`，用户执行 `RemoteToLocal` 同步且 `delete` 为 false
- **THEN** 远程文件 `foo` 保留不变，本地目录 `foo` 被替换为从远程下载的文件

#### Scenario: 冲突删除先于传输
- **WHEN** 本地存在文件 `foo`、远程存在目录 `foo`，用户执行 `LocalToRemote` 同步
- **THEN** 插件先删除远端目录 `foo` 再上传本地文件，传输成功而非先失败

### Requirement: 远程符号链接下载安全
下载远程符号链接前 MUST 校验链接目标仅允许相对路径且按链接父目录解析后不逃出本地同步根/工作区；绝对路径、盘符/UNC 与越界 `..` MUST 拒绝。本地链接 SHALL 先在临时路径创建成功后再替换现有目标，创建失败 MUST 保留现有本地文件且不计为成功；Windows SHALL 按目标类型使用文件或目录符号链接。

#### Scenario: 拒绝越界符号链接目标
- **WHEN** 远程符号链接目标为 `../../outside` 且本地已有同名文件
- **THEN** 插件不创建该链接、保留原本地文件并记录失败

#### Scenario: 链接创建失败不丢文件
- **WHEN** 本地已有文件且系统拒绝创建符号链接（如 Windows 无权限）
- **THEN** 原文件内容保持不变

### Requirement: 大文件下载写入
下载文件不超过 16 MiB 时 SHALL 继续通过 `winc/writeFile` 写入；超过 16 MiB 时 MUST 绕过 `winc/writeFile` 的 16 MiB 总长度限制，仅对位于工作区或缓存根内且不逃逸的本地路径以临时文件加原子替换直接写入，保留失败清理与时间戳设置。

#### Scenario: 下载超过 16 MiB 文件
- **WHEN** 远程存在 17 MiB 文件且用户下载到本地工作区
- **THEN** 下载成功，文件大小与 SHA-256 与远程内容一致

#### Scenario: 大文件目标经本地符号链接逃逸
- **WHEN** 待写入路径经工作区内已有符号链接指向工作区外
- **THEN** 插件拒绝写入工作区外路径

### Requirement: 上传变更文件解析与删除确认
`上传变更文件` SHALL 使用 `git status --porcelain=v1 -z` 或等价无歧义解析，正确支持含空格、引号与非 ASCII 字符的路径；对 Git 删除（`D`）的对应远程文件 MUST 在删除前询问用户确认（默认取消），用户取消 MUST NOT 删除任何远程文件；README MUST 说明该行为及重命名/删除影响。

#### Scenario: 含空格文件名上传
- **WHEN** Git 工作区中 `a b.txt` 为未跟踪或已修改文件
- **THEN** 插件按真实文件名把内容上传到远程 `a b.txt`，不包含引号或转义字符

#### Scenario: 取消上传变更的远程删除
- **WHEN** Git 显示文件已被删除且用户取消删除确认
- **THEN** 对应远程文件保持不变且不报告删除成功

#### Scenario: 确认后删除远程文件
- **WHEN** Git 显示文件已被删除且用户确认删除
- **THEN** 插件删除对应远程文件并计入成功统计

### Requirement: 远程条目与新建名称控制字符校验
远程目录条目名称、用户新建的远程文件/文件夹名称以及同步涉及的远程路径 MUST 拒绝控制字符（含 CR、LF、NUL、DEL）与危险路径段，防止 FTP 命令注入和错误路径映射。

#### Scenario: 远端条目包含换行被拒绝
- **WHEN** 远程服务器返回名称含 `\r\n` 的条目
- **THEN** 插件拒绝该条目且不将其写入本地路径或发送到 FTP 命令

#### Scenario: 新建名称包含控制字符被拒绝
- **WHEN** 用户输入包含换行的远程文件名
- **THEN** 插件报错并且不创建远程文件

### Requirement: SFTP 原子上传降级
SFTP 服务器对 `posix-rename@openssh.com` 返回不支持错误时，插件 SHALL 将原子重命名视为未执行并回退到删除目标后普通重命名；服务器不支持扩展 MUST NOT 导致临时文件上传整体失败。其它重命名错误 SHALL 保持为失败并清理临时文件。

#### Scenario: SFTP 不支持 posix-rename
- **WHEN** 服务器对 `posix-rename` 返回不支持错误且上传启用 `useTempFile` 与 `openSsh`
- **THEN** 插件回退到普通重命名并完成上传，不把上传判为失败
