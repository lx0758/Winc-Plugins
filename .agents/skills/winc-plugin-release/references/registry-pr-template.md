# Winc Registry PR 正文模板与要素

对照 Winc Registry 的 `.github/pull_request_template.md`、`.github/CONTRIBUTING.zh-CN.md` 与 `docs/plugins/README.zh-CN.md`，社区代码插件首次收录/版本更新的 PR 正文至少包含以下要素。把 `<...>` 替换为实际值后保存为文件，通过 `publish-registry-pr.py --body-file <file>` 传入。

```markdown
## Summary

Add/Update `<plugin-id>` `<version>` to Winc Registry — <一句话说明插件功能>。

| Plugin | Before | After | Upstream commit |
| --- | --- | --- | --- |
| `<plugin-id>` | — / `<旧版本>` | `<version>` | https://github.com/lx0758/Winc-Plugins/commit/<pinned_commit> |

- Plugin ID: `<plugin-id>`
- Version: `<version>`
- Repository: `lx0758/Winc-Plugins`
- Path: `plugins/<name>`
- Release: https://github.com/lx0758/Winc-Plugins/releases/tag/<name>-v<version>
- CI build: <GitHub Actions run URL>

`main.binaries` in the pinned commit contains the release asset URLs, SHA-256 digests and sizes for all `<N>` targets. The pinned commit `<pinned_commit>` is the auto-commit that writes `main.binaries` back to `master` after the CI build; tag `<name>-v<version>` points to it.

**Review**

- Commands: <菜单/页面/设置概要，或列出命令 ID>
- Permissions: <从 plugin.json 摘录权限，如 file scope all；process 自身/git/ssh；无额外权限>
- External tools: <例如 git、ssh、Winc 最低版本；说明无遥测/外部数据收集，以及数据访问说明链接>
- 首次收录时说明插件在仓库中的目录结构、LICENSE 与第三方声明

**Checks**

- `<单元测试命令>`: passed（数量）
- `<集成测试命令>`: passed（关键覆盖）
- `<清单检查命令>`: 0 errors, 0 warnings
- 本地 `registry check` / `registry review`（如已执行）：结果
- CI run `<run_url>`: test/build/macos/release 结果
```

## 检查清单

- [ ] PR 只新增/修改 `plugins/<plugin-id>.toml`，未修改 `index.json`（`index.json` 由 Registry Actions 生成）
- [ ] 注册文件字段：`repository`、`owner_id`、`repository_id`、`path`、`version`、`commit`（40 位小写 SHA，在默认分支历史中）与 `plugin.json` 一致
- [ ] `[[authors]]` 放在所有顶层字段之后，`name` 与 `github` 正确
- [ ] 如果清单未提供分类，在注册文件顶层字段区提供合法 `categories`；清单已提供则不冲突
- [ ] 代码插件：`main.binaries` 覆盖所有平台/架构，URL 指向本仓库 GitHub Release 资产，SHA-256 与大小匹配；源码与构建工作流在同一公开仓库
- [ ] 许可证文件与本仓库声明一致；README 说明数据访问
- [ ] 文中附上 Upstream commit 链接、Release 链接与 GitHub Actions 构建记录链接
- [ ] 说明 pinned commit 是包含 `main.binaries` 的自动提交（若如此），且 tag 指向它
- [ ] 未包含凭据、token 或敏感路径内容
- [ ] 首次收录 PR 来自用户 fork 的分支；检查可能先处于 `action_required`，等待维护者批准

## 上游参考链接

- <https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.zh-CN.md>
- <https://github.com/DEEIX-AI/winc-registry/blob/main/.github/pull_request_template.md>
- <https://github.com/DEEIX-AI/winc-registry/blob/main/docs/publication.zh-CN.md>
- <https://github.com/DEEIX-AI/winc-registry/blob/main/docs/plugins/README.zh-CN.md>
