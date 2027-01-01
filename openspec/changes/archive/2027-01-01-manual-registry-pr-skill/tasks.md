# Tasks

## 1. 移除自动创建 Registry PR

- [x] 1.1 从 `.github/workflows/sftp.yml` 删除 `registry-pr` job、job 级 outputs、`GHP_TOKEN` 说明与脚本路径触发，并更新工作流头部/步骤注释；验证：`rg 'GHP_TOKEN|registry-pr|publish-registry-pr' .github/` 无输出，YAML 可解析且 jobs 仅剩 `test/build/macos/release`
- [x] 1.2 移除 `.github/scripts/publish-registry-pr.py` 的 CI 引用并清理空目录；验证：`.github/scripts` 不存在且工作流无引用

## 2. 创建项目技能与手动脚本

- [x] 2.1 将脚本迁移到 `.agents/skills/winc-plugin-release/scripts/publish-registry-pr.py`，更新 docstring 声明仅由技能手动调用，并增加 `--body-file` 参数；验证：`python3 -m py_compile` 通过且 `--help` 显示 `--body-file`
- [x] 2.2 创建 `.agents/skills/winc-plugin-release/SKILL.md`，包含授权门禁、发布步骤、Registry PR 手动流程、失败处理与禁止事项（不自动触发）；验证：文件存在且 OpenCode 已发现 `winc-plugin-release` 技能
- [x] 2.3 创建 `.agents/skills/winc-plugin-release/references/registry-pr-template.md`，覆盖上游 PR 模板要求的 Summary/Review/Checks 与检查清单；验证：模板包含 Plugin 表格、Upstream commit 链接、命令/权限/外部工具与校验结果

## 3. 创建 AGENTS.md 发布授权规则

- [x] 3.1 新增根目录 `AGENTS.md`，明确未经当次对话明确授权禁止改版本号/推送发版提交/打 tag/创建 Release/提交或更新 Registry PR 等，定义什么不算授权与授权后的执行边界；验证：`AGENTS.md` 存在并在新会话被 OpenCode 加载
- [x] 3.2 在 `AGENTS.md` 中指向 `.agents/skills/winc-plugin-release/SKILL.md` 与 Registry PR 模板；验证：路径存在

## 4. 文档与 Spec 同步

- [x] 4.1 更新 `README.md`、`README.zh-CN.md`、`plugins/sftp/README.md`、`plugins/sftp/README.zh-CN.md`：说明不再自动创建 Registry PR、不需要 `GHP_TOKEN`、发布与 Registry 流程改用项目技能及发布授权规则；验证：`rg 'GHP_TOKEN|registry-pr'` 仅剩“不再需要/已移除”说明，无旧自动流程描述
- [x] 4.2 新增 `manual-registry-pr-skill` change 的 `sftp/runtime` delta，移除自动 Registry PR 要求，新增发布授权门禁与手动 Registry PR 技能要求，并修正首次收录描述；验证：`openspec validate manual-registry-pr-skill --strict` 通过

## 5. 集成验证

- [x] 5.1 校验工作流 YAML、Python 脚本语法与 `git diff --check`；验证：全部退出码 0
- [x] 5.2 确认本次改动不涉及插件源码/版本号，不触发发布；验证：`git diff` 中无 `plugins/*/plugin.json` 版本变化
