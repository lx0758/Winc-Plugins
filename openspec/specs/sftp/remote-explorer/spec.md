# sftp/remote-explorer Specification

## Purpose

定义 SFTP 远程浏览器页面的可见性门控与交互行为，包括远程目录浏览、原生树选择与底部操作栏、双击打开、拖拽上传、Diff、远程文件查看与编辑回写及远程管理动作。

## Requirements

### Requirement: 配置门控的菜单入口与远程浏览器页面
插件 SHALL 以 `when.projectFiles` 门控文件/文件夹/项目菜单入口，仅在项目存在 `.winc/sftp.json` 或 `.vscode/sftp.json` 时显示；MUST NOT 声明侧栏图标按钮、标题栏（toolbar）按钮与快捷键。远程浏览器页面 SHALL 仅在用户右键具体配置对应的文件夹并选择 `SFTP：远程浏览器` 时，通过 `winc/showPage` 打开或聚焦（manifest 要求 Winc `>=0.4.1-nightly.4` / capabilities revision 48，不提供旧版降级入口）；未配置项目 SHALL 不显示任何 SFTP 常驻界面元素。

#### Scenario: 未配置项目
- **WHEN** 项目根目录不存在任何受支持的 SFTP 配置文件
- **THEN** 文件/文件夹/项目菜单与工具栏中都不出现 SFTP 相关项，插件进程也不启动

#### Scenario: 从配置文件夹打开远程浏览器
- **WHEN** 配置存在且用户右键某个配置对应的文件夹并选择 `SFTP：远程浏览器`
- **THEN** 插件根据右键路径解析所属配置，记录该配置项为活动项并通过 `winc/showPage` 打开远程浏览器页面；页面顶部显示该配置对应的远程根路径

### Requirement: 远程浏览器操作反馈与列表刷新
远程浏览器执行删除、下载、打开、对比、上传或新建期间，SHALL 显示本地化进行中指示并禁用相关操作按钮；删除完成后 SHALL 立即从当前列表移除已删除项并重新加载所在目录，最终 SHALL 清除进行中状态并恢复按钮。

#### Scenario: 删除后列表即时刷新
- **WHEN** 用户在远程浏览器确认删除一个远程文件或文件夹
- **THEN** 删除期间页面显示“正在删除…”并禁用操作按钮；删除成功后该条目立即从列表消失，所在目录被重新加载且按钮恢复可用

#### Scenario: 右键路径不属于任何配置
- **WHEN** 用户右键不属于任何 `context` 的文件夹并点击配置级动作（远程浏览器/上传变更文件/打开 SSH 终端/测试连接）
- **THEN** 插件只显示短提示“无法操作：所选路径不在已配置的 context 范围内”，不执行动作

### Requirement: 远程目录浏览与懒加载
打开 SFTP 远程浏览器时，插件 SHALL 按当前活动配置项的 `remotePath` 列出目录内容；多配置项时页面顶部 SHALL 提供配置项下拉选择（仅配置选择，无 Profile 概念）；应用 `remoteExplorer.filesExclude` 排除匹配条目、按 `remoteExplorer.order` 排序；文件夹展开时 SHALL 才加载其子项；超出单次渲染节点/控件上限的大目录 SHALL 在树中提供「显示更多 (已显示/总数)」节点分页；未加载的子目录展开时显示本地化“加载中…”占位并懒加载。

#### Scenario: 首次打开远程浏览器
- **WHEN** 用户打开 SFTP 远程浏览器页面
- **THEN** 插件连接当前配置项并展示其 `remotePath` 下的文件与文件夹

#### Scenario: 展开文件夹懒加载
- **WHEN** 用户展开一个尚未加载的远程文件夹
- **THEN** 插件从服务器读取该文件夹子项并更新视图

#### Scenario: 排除文件
- **WHEN** `remoteExplorer.filesExclude` 包含 `*.log` 且远程目录中存在 `app.log`
- **THEN** 远程浏览器不显示 `app.log`

#### Scenario: 大目录分页
- **WHEN** 某个远程目录包含超过单页可渲染数量的条目
- **THEN** 插件只渲染一页并在该目录末尾显示「显示更多」节点，用户点击后增加该目录分页上限并刷新视图

### Requirement: 原生树选择与选中项操作栏
远程浏览器 SHALL 使用 Winc 原生 `tree` 节点渲染目录树，保证同级条目与文件/文件夹图标和名称对齐、缩进随层级递增，并支持键盘上下移动选择与左右展开/折叠。由于 Winc 页面不支持逐行右键菜单与树节点内的行内按钮，插件 SHALL 在底部操作栏为当前选中项提供下载、打开/查看、与本地对比、删除，文件夹另有上传到此。

#### Scenario: 双击远程文件
- **WHEN** 用户快速双击未选中的远程文件条目
- **THEN** 插件按 `downloadOnOpen` 规则处理该文件

#### Scenario: 单击选中
- **WHEN** 用户单击某个远程条目
- **THEN** 该条目高亮为当前选中项，底部操作栏显示作用于它的下载/打开/对比/删除（或文件夹的上传到此处）按钮

#### Scenario: 展开远程文件夹
- **WHEN** 用户点击或按右键展开一个尚未加载的远程文件夹
- **THEN** 插件懒加载其子项并在树中缩进显示

### Requirement: 拖拽上传
远程浏览器页面 SHALL 接受从系统或 Winc 拖入的文件与文件夹；收到拖放事件后插件 SHALL 将拖入的本地路径上传到当前选中的远程文件夹，未选中文件夹时上传到远程根目录。

#### Scenario: 拖拽文件到远程浏览器
- **WHEN** 用户把本地文件拖放到远程浏览器页面且当前选中某个远程文件夹
- **THEN** 插件把该文件上传到该远程文件夹内；未选中文件夹时上传到当前配置的 `remotePath` 根目录

### Requirement: 远程文件打开模式
`downloadOnOpen` SHALL 支持 `false`（仅按显式动作打开/下载）、`true`（打开即下载到本地映射路径并打开）与 `"confirm"`（打开前让用户确认）；插件设置中的 `downloadWhenOpenInRemoteExplorer`（默认 `true`）SHALL 决定远程浏览器默认使用「Edit in Local」还是「View Content」；View Content SHALL 下载到系统缓存目录（`winc-sftp/cache/`）的临时文件并以 `readOnly: true` 打开，不写入工作区；打开只读文件时 SHALL 清理超过 24 小时的旧缓存。

#### Scenario: downloadOnOpen 为 true
- **WHEN** `downloadOnOpen:true` 且用户激活远程文件
- **THEN** 插件下载该文件到本地映射路径并打开编辑

#### Scenario: downloadOnOpen 为 confirm
- **WHEN** `downloadOnOpen:"confirm"` 且用户激活远程文件
- **THEN** 插件先让用户确认是否下载，再决定是否下载并打开

#### Scenario: View Content
- **WHEN** 用户对远程文件执行 View Content
- **THEN** 插件以只读方式展示远程内容而不覆盖本地同名文件

### Requirement: 本地与远程 Diff
插件 SHALL 提供本地文件与对应远程内容、以及当前活动文件与远程内容的差异比较动作，使用 Winc 差异视图展示两侧内容与标题；远程内容不存在时 SHALL 给出明确提示。

#### Scenario: 对比本地与远程文件
- **WHEN** 用户对某个已存在的本地文件执行与远程对比
- **THEN** 插件读取远程内容并打开差异标签展示本地与远程差异

#### Scenario: 对比活动文件
- **WHEN** 用户对当前编辑器中的文件执行与远程对比
- **THEN** 插件打开该文件与对应远程内容的差异标签

#### Scenario: 远程文件不存在
- **WHEN** 本地存在文件而远程对应路径不存在且用户执行对比
- **THEN** 插件提示远程文件不存在而不打开空的差异视图

### Requirement: 远程文件打开与回写
远程文件 View Content SHALL 下载到系统缓存目录临时文件并以 `readOnly: true` 通过 Winc 打开，不写入工作区；Edit in Local 模式 SHALL 下载到本地映射路径后通过 Winc 打开，保存时 SHALL 上传回原远程路径，并避免与自动上传、文件监听产生重复上传或回环。

#### Scenario: 打开远程文件
- **WHEN** 用户从远程浏览器以 Edit in Local 打开一个远程文件
- **THEN** 插件下载该文件到本地路径并在编辑器标签中打开

#### Scenario: 保存远程文件回传
- **WHEN** 用户保存一个以回写方式打开的远程文件
- **THEN** 插件将该文件的新内容上传回原远程路径

#### Scenario: View Content 使用系统缓存
- **WHEN** 远程文件以 View Content 方式打开
- **THEN** 临时文件位于系统缓存目录 `winc-sftp/cache/` 并以只读方式打开，不创建任何工作区文件；超过 24 小时的旧缓存会在下次打开时清理

### Requirement: 刷新与导航
远程浏览器 SHALL 显示当前配置项、当前远程路径与连接状态，并提供刷新当前目录、刷新活动远程文件、在本地文件树中显示对应文件、在远程浏览器中定位当前文件等动作。

#### Scenario: 刷新远程目录
- **WHEN** 用户点击刷新或执行刷新动作
- **THEN** 插件重新读取当前目录并更新条目

#### Scenario: 刷新活动远程文件
- **WHEN** 用户对已打开的远程文件执行刷新
- **THEN** 插件从服务器重新读取该文件内容并更新对应的本地映射文件或只读缓存文件

#### Scenario: 在远程浏览器中定位文件
- **WHEN** 用户对本地文件执行在远程浏览器中定位
- **THEN** 插件展开到对应远程路径并选中该文件（若存在）

### Requirement: 远程管理动作
插件 SHALL 提供远程新建文件、新建文件夹、删除远程项（删除前确认）动作，并在动作完成后刷新受影响的目录视图。新建文件或文件夹时若目标已存在，插件 MUST 先询问用户是否覆盖且默认选择取消；用户取消或无法询问时 MUST NOT 截断、清空或替换现有目标。

#### Scenario: 新建远程文件夹
- **WHEN** 用户在远程目录中执行新建文件夹并输入不存在的名称
- **THEN** 插件在该目录下创建文件夹并刷新显示

#### Scenario: 新建同名远程文件先确认
- **WHEN** 用户新建文件而远程同名文件已存在，并在确认框中取消
- **THEN** 插件不写入空文件，原有远程文件内容保持不变

#### Scenario: 确认后覆盖远程文件
- **WHEN** 用户新建文件而远程同名文件已存在，并在确认框中选择覆盖
- **THEN** 插件按用户选择创建/覆盖该目标并刷新目录

#### Scenario: 删除远程文件
- **WHEN** 用户删除远程文件并确认
- **THEN** 插件删除远程文件并从当前视图移除该项

### Requirement: 浏览器命令覆盖
插件 SHALL 提供可在远程浏览器操作栏或命令面板调用的命令：Edit in Local、View Content、Diff with Remote、Diff Active File with Remote、Create File、Create Folder、Delete Remote、Refresh、Refresh Active Remote File、Reveal in Explorer、Reveal in Remote Explorer、Open SSH in Terminal。

#### Scenario: 通过命令面板执行远程操作
- **WHEN** 用户在命令面板执行 View Content 或 Delete Remote
- **THEN** 插件对当前选中的远程项执行对应动作

### Requirement: 远程浏览器过滤不安全条目
远程浏览器列出远程目录时 SHALL 过滤名称为空、`.`、`..`、包含路径分隔符或路径含 `..` 的条目，不得将其渲染到树中或作为后续操作的路径。

#### Scenario: 恶意条目不出现在浏览器
- **WHEN** 远程服务器在目录列表中返回 `../evil.txt`
- **THEN** 远程浏览器树不显示该条目，普通合法条目正常显示

### Requirement: 多配置浏览器操作目标
存在多个配置项时，远程浏览器的列出、上传、拖拽上传、新建文件/文件夹等未绑定具体树节点路径的操作 SHALL 使用当前选中的配置项，MUST NOT 回退使用第一个配置项；操作远程路径时 SHALL 优先按选中的配置解析归属。

#### Scenario: 多配置下上传使用选中配置
- **WHEN** 配置 A 与 B 分别映射不同远程目录，用户在远程浏览器切换到 B 后点击上传文件
- **THEN** 文件上传到 B 的远程根目录，不写入 A 的目录

#### Scenario: 多配置下拖拽上传到选中配置根
- **WHEN** 用户切换到配置 B 且未选中任何文件夹，然后把本地文件拖到远程浏览器
- **THEN** 文件上传到 B 的远程根目录
