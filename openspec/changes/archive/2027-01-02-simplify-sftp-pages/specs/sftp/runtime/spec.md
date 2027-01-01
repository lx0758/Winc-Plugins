# Spec Delta

## ADDED Requirements

### Requirement: 插件页面集合与插件输出
插件清单 SHALL 仅声明 `remote` 页面（标题「远程浏览器」/ `Remote Explorer`，不含 `SFTP` 前缀）；MUST NOT 声明 SFTP 命令页或自定义调试输出页。插件日志 SHALL 写入 stderr 并交由 Winc 内置只读「查看输出」标签展示（`debug` 开启时包含详细连接与传输日志），MUST NOT 通过自建页面展示日志。

#### Scenario: 命令面板页面入口
- **WHEN** 用户在命令面板查看 SFTP 相关入口
- **THEN** 插件只提供打开「远程浏览器」页面入口，日志通过 Winc 内置「查看输出」查看，不再出现 SFTP 命令页或自定义调试输出页

#### Scenario: 日志进入插件输出
- **WHEN** 插件记录错误或（开启 `debug` 时）传输日志
- **THEN** 日志行写入 stderr，由 Winc 内置只读插件输出标签展示并带行号，不渲染自建日志页面

## MODIFIED Requirements

### Requirement: 插件设置
插件 SHALL 在清单中声明扁平插件设置，至少包括 `debug`（向 Winc 插件输出写入详细日志）与 `downloadWhenOpenInRemoteExplorer`（远程浏览器打开文件默认只读查看，默认值为 `true`），并通过 `winc/initialize` 与 `winc/settingsChanged` 读取其值。

#### Scenario: 打开调试日志
- **WHEN** 用户将 `debug` 设为 true
- **THEN** 插件向Winc 插件输出（stderr）页输出详细连接与传输日志，且不包含敏感凭据

#### Scenario: 修改远程浏览器默认行为
- **WHEN** 用户把 `downloadWhenOpenInRemoteExplorer` 设为 true（默认值）
- **THEN** 远程浏览器对文件打开动作默认使用 View Content（下载到系统缓存目录临时文件并以 `readOnly: true` 在编辑器中打开，不写入工作区）

### Requirement: 通知格式与本地化错误提示
所有面向用户的通知、错误分类、对话框标题、状态栏工作状态与页面文案 SHALL 来自 `locales/en-US.json` 与 `locales/zh-CN.json` 中按当前界面语言选择的词条；通知 SHALL 使用简短本地化「标题：描述」/「Title: description」文案，插件消息 MUST NOT 自带 `SFTP:` 前缀（Winc 会自动添加插件名前缀）。常见技术错误 SHALL 映射为可理解类别（未找到配置、缺少凭据或取消输入、私钥不可读、超时、无法连接、认证失败、权限不足、协议不支持符号链接等），未知错误统一提示“操作失败，详情见 Winc 插件输出”；完整原始技术错误 SHALL 写入Winc 插件输出（stderr）日志。

#### Scenario: 上传失败
- **WHEN** 连接超时导致上传失败
- **THEN** 用户看到类似“上传失败：连接超时”的本地化短通知，完整技术错误写入Winc 插件输出（stderr）

#### Scenario: 未命中任何 context 的路径
- **WHEN** 用户在本地文件树对不属于任何已配置 context 的文件或文件夹点击上传菜单
- **THEN** 菜单仍可点击，但只显示一条非错误轻提示“无法操作：所选路径不在已配置的 context 范围内”（英文界面为对应英文提示），完整 `no configuration context matches ...` 仅写入调试日志而非通知或 stderr

#### Scenario: 中文与英文界面
- **WHEN** Winc 界面语言分别为 zh-CN 与 en-US
- **THEN** 通知、对话框标题（如密码/私钥口令/新建文件）、状态栏工作状态、远程浏览器按钮与提示均显示对应语言，且不出现未翻译的硬编码英文或动作 ID

### Requirement: 调试日志与传输记录
当插件设置 `debug` 为 true 时，插件 SHALL 向 stderr 写入调试级日志，由 Winc 内置「查看输出」只读标签展示；未开启 `debug` 时 MUST NOT 输出调试级日志。信息/错误等普通日志 SHALL 始终写入 stderr 供 Winc 插件输出展示。开启调试日志后，上传、下载、Edit in Local 回写、目录列表、远程创建/删除、同步计划与汇总、符号链接处理等传输记录 SHALL 写入调试日志；本地路径 SHALL 使用工作区相对路径（多配置时包含 context 目录前缀，如 `0.debian/config.sh`），远程路径使用绝对路径；凭据 MUST NOT 出现在日志中。

#### Scenario: 上传/下载记录
- **WHEN** 开启调试日志并上传 `0.debian/config.sh` 到 `/home/liux/server/config.sh`，随后下载回来
- **THEN** Winc 插件输出（stderr）包含 `uploaded 0.debian/config.sh -> /home/liux/server/config.sh (271 bytes)` 与 `downloaded /home/liux/server/config.sh -> 0.debian/config.sh (271 bytes)` 等记录

#### Scenario: 同步记录
- **WHEN** 开启调试日志并执行同步
- **THEN** 日志记录同步方向计划（transfer 数、deletion 数）、每个传输结果及最终 uploaded/downloaded/deleted/failed 汇总

#### Scenario: 关闭调试日志
- **WHEN** `debug` 为 false
- **THEN** 调试级传输记录不写入 stderr 或 Winc 插件输出，错误仍写入 Winc 插件输出（stderr）并在需要时显示本地化通知
