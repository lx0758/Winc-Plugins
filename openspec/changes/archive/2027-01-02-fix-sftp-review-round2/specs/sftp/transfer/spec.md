# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
