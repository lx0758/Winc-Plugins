# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
