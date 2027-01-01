# Tasks

## 1. 下载与符号链接

- [x] 1.1 修复 `download_path` 向 `download_dir_recursive` 传递 `rel` 作为 `rel_dir`，补充远程根/子目录同名文件的集成测试
- [x] 1.2 下载符号链接前校验目标：拒绝绝对路径、盘符/UNC、逃出工作区/同步根的 `..`；失败保留已有本地文件且不增成功计数
- [x] 1.3 符号链接先在临时路径创建成功后再替换目标；Windows 按目标类型尝试文件/目录链接；清理临时链接
- [x] 1.4 为上述场景增加 Rust 单元测试与 Mock Winc 集成测试（越界链接、已有文件保留、Windows 行为可条件测试）

## 2. 同步安全、作用域与类型冲突

- [x] 2.1 移除 `is_missing_remote_path` 的裸 `550` 匹配；只匹配明确不存在短语并排除权限拒绝文本
- [x] 2.2 同步根目录与 `RemoteToLocal` 方向的远程列目录失败一律中止；仅 `LocalToRemote`/`Both` 明确不存在子目录视为空；补充 SFTP 拼错 `remotePath` 与 FTP 550 集成测试
- [x] 2.3 为文件夹右键同步传递所选文件夹相对 `context` 的 `rel` 作用域；项目菜单保持所有配置完整同步；补充只改 `a` 不改 `b` 的测试
- [x] 2.4 类型冲突按方向处理：`LocalToRemote` 只删远端目标、`RemoteToLocal` 只删本地目标、`Both` 按较新侧替换；冲突删除在对应传输前执行；遵守 `ignoreExisting`/`skipCreate`；补充三种方向与顺序测试
- [x] 2.5 确保同步删除确认仍默认取消，测试取消时不执行任何删除

## 3. 大文件下载与本地写入安全

- [x] 3.1 `wapi::write_file` 对 >16 MiB 的 `WsPath::Local` 使用同目录唯一临时文件 + 原子替换直接写入；≤16 MiB 保留 `winc/writeFile`
- [x] 3.2 直写前校验目标父目录 canonicalize 位于工作区或 `winc-sftp/cache` 根内且无符号链接逃逸；失败清理临时文件；测试 17 MiB 下载与符号链接逃逸拒绝
- [x] 3.3 验证大文件上传/读取仍有 512 KiB range 分块工作，补充回归测试

## 4. SSH 参数与配置校验

- [x] 4.1 `src/ssh.rs` 改为白名单：安全 `-o` 键集合与最小短选项集合；删除 `-I`；归一化 key（去引号/空白/小写）后匹配；拒绝引号绕过、控制字符、非选项 token
- [x] 4.2 增加单元/集成测试：`-o '"ProxyCommand" cmd'`、`-I`、`SmartcardDevice`、`PKCS11Provider`、`SecurityKeyProvider` 被拒绝；常用安全选项通过
- [x] 4.3 配置解析校验 `host`/`remotePath`/`context`/`hop` 无控制字符，`remotePath`/`context` 无 `..` 段；无效配置报错不连接；补充单元测试
- [x] 4.4 `validate_remote_entry_name` 与 `create_remote_entry` 拒绝所有控制字符；补充单元/集成测试

## 5. Git 变更上传与删除确认

- [x] 5.1 使用 `git status --porcelain=v1 -z -uall -- <pathspec>` 解析（含 rename/copy 双路径），支持空格/引号/非 ASCII 路径；补充含空格文件名上传测试
- [x] 5.2 收集 Git 删除项，在删除远程对应文件前统一确认（默认取消）；取消不删除；补充取消/确认测试
- [x] 5.3 更新插件中英文 README，说明上传变更文件对 Git 删除/重命名的远端影响；补充文档检查

## 6. 临时文件、原子重命名与深度扫描修复

- [x] 6.1 `write_remote_file` 使用唯一临时名并失败清理；SFTP `rename_atomic` 不支持 `posix-rename` 时返回 `Ok(false)` 走回退；补充单元/集成测试
- [x] 6.2 `LocalBackend::rename_atomic` 失败不先删除目标造成丢失；改进备份/回滚或保留原目标
- [x] 6.3 `RemoteUiState::reset_for_config` 清理 `pending_open`/`pending_delete`（以及必要的 busy 状态）；补充切换配置测试
- [x] 6.4 移除已无 UI 入口的 `toggle-auto-upload` 动作/状态或提供明确入口并文档化；验证 `rg` 无死入口
- [x] 6.5 `open-ssh-terminal` 允许含空格的私有密钥路径（仅拒绝控制字符/换行）；补充单元测试
- [x] 6.6 修复 `parse_hop` 端口范围回绕、空主机与 `interactiveAuth` 数组非字符串被静默忽略的问题，与顶层配置校验保持一致；补充单元测试
- [x] 6.7 `config_entry_for_remote` 与 `remote_path_for_cache` 遇到单个无效配置时跳过并继续匹配其他配置；补充测试

## 7. 发布产物可用性与最终验证

- [x] 7.1 在发布技能/Registry 脚本中增加发布产物校验：Release 非 Draft、六个资产可下载且大小/SHA-256 与 `main.binaries` 一致、tag 指向包含 `main.binaries` 的 commit；验证失败时不更新 Registry PR
- [ ] 7.2 清理/重发当前 Draft `sftp-v0.1.1`（需用户明确授权后执行）；确保 `plugin.json` 版本、`main.binaries`、tag、Release 资产一致
- [x] 7.3 运行 `cargo fmt --check`、`cargo test`、完整集成测试与 `winc plugin check`，并重新构建 Linux/Windows release 产物供本地测试
- [x] 7.4 运行 `openspec validate fix-sftp-review-round2 --strict`；全部通过后汇报 diff 等待用户确认提交（不自动 commit/push）
