# Spec Delta

## MODIFIED Requirements

### Requirement: 配置门控的菜单入口与远程浏览器页面
插件 SHALL 以 `when.projectFiles` 门控文件/文件夹/项目菜单入口，仅在项目存在 `.winc/sftp.json` 或 `.vscode/sftp.json` 时显示；MUST NOT 声明侧栏图标按钮、标题栏（toolbar）按钮与快捷键。远程浏览器页面 SHALL 仅在用户右键具体配置对应的文件夹并选择 `SFTP：远程浏览器` 时，通过 `winc/showPage` 打开或聚焦（manifest 要求 Winc `>=0.4.1-nightly.4` / capabilities revision 48，不提供旧版降级入口）；未配置项目 SHALL 不显示任何 SFTP 常驻界面元素。

#### Scenario: 未配置项目
- **WHEN** 项目根目录不存在任何受支持的 SFTP 配置文件
- **THEN** 文件/文件夹/项目菜单与工具栏中都不出现 SFTP 相关项，插件进程也不启动

#### Scenario: 从配置文件夹打开远程浏览器
- **WHEN** 配置存在且用户右键某个配置对应的文件夹并选择 `SFTP：远程浏览器`
- **THEN** 插件根据右键路径解析所属配置，记录该配置项为活动项并通过 `winc/showPage` 打开远程浏览器页面；页面顶部显示该配置对应的远程根路径
