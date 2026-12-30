# Winc SFTP Plugin

A Winc code plugin that brings the familiar VS Code `sftp.json` workflow to [Winc](https://github.com/DEEIX-AI/Winc): upload on save, upload/download, directory sync, changed-file upload, a remote explorer and diff over **SFTP, FTP and FTPS**.

- Plugin id: `liux.sftp`
- Local Winc workspaces only (Winc SSH remote workspaces are not supported; runtime disables the plugin and rejects actions; manifest-level switch pending Winc issue #3514)
- Requires: Winc `>=0.4.1-nightly.4` (for `winc/showPage` in capabilities revision 48), Rust 1.89+ for building
- Configuration: `.winc/sftp.json` (VS Code `sftp.json` compatible), with read-only fallback to `.vscode/sftp.json`

## Features

- **Protocols**: SFTP (SSH), plain FTP, FTPS — explicit (`secure: true`), control-channel-only (`secure: "control"`), implicit (`secure: "implicit"`) and `protocol: "ftps"` alias; plus the compatible `protocol: "local"` backend.
- **SFTP authentication**: password, private key + passphrase (string or prompt), ssh-agent, keyboard-interactive (boolean prompt or preset answer array), `~/.ssh/config` lookup, `algorithms` overrides, multi-hop `hop` jump hosts (each hop's private key is read from the previous hop's filesystem).
- **Transfers**: upload/download active file, active folder, project, file/folder context actions, Force variants, upload changed Git files, upload on save, watcher auto upload/delete, temporary-file/atomic uploads, `filePerm`/`dirPerm`, timestamp/mode preservation, symlink copying, concurrency and cancel.
- **Sync**: Local → Remote, Remote → Local, both directions, with mtime/size comparison, `remoteTimeOffsetInHours`, `delete` (with confirmation), `skipCreate`, `ignoreExisting`, `update`.
- **Remote explorer**: on-demand browser page using Winc’s native tree (aligned rows, folder indentation, keyboard navigation) with lazy directory loading, selected-item action bar, double-click open, drag-and-drop upload, diff with local, open remote file (Edit in Local or read-only View Content; View Content downloads to a temporary file in the system cache directory and opens it read-only in the editor, without writing to the workspace), refresh, create file/folder and pagination for large directories.
- **Lightweight activation**: the manifest does not declare `main.documents`. No background process starts until you actually use SFTP in a project; the process then stays alive through its `winc/watchFiles` subscription while a config exists. The status bar shows the current work state (Idle/Uploading/Downloading/Syncing/Deleting). In projects without `.winc/sftp.json` / `.vscode/sftp.json`, no SFTP menu entries appear.
- **Settings**: `debug`, `printDebugLog`, `downloadWhenOpenInRemoteExplorer`.
- **Logs**: notifications, status bar state and an “SFTP Output” page.

## Install for development

```bash
cd plugins/sftp
./scripts/build.sh          # cargo build --release, copies binary to .winc-bin/winc-sftp
winc plugin check .          # optional, requires Winc CLI
```

Then in Winc: **Settings → Plugins → Add plugin → Load development plugin** and select the `plugins/sftp` directory. Enable the plugin and approve its permissions (file access and starting the plugin binary, `git` and `ssh`; no terminal-inspection permission is requested).

## Configuration

Create `.winc/sftp.json` in your project (command **SFTP: Config**), for example:

```json
{
  "name": "Production",
  "protocol": "sftp",
  "host": "example.com",
  "port": 22,
  "username": "deploy",
  "privateKeyPath": "~/.ssh/id_ed25519",
  "remotePath": "/var/www/app",
  "uploadOnSave": true,
  "useTempFile": true,
  "openSsh": true,
  "ignore": [".git", ".winc", "node_modules", "*.log"],
  "watcher": {
    "files": "dist/*.{js,css}",
    "autoUpload": true,
    "autoDelete": false
  },
  "syncOption": {
    "delete": false,
    "skipCreate": false,
    "ignoreExisting": false,
    "update": true
  },
}
```

Supported VS Code compatible fields include `name`, `context`, `protocol` (`sftp`/`ftp`/`ftps`/`local`), `host`, `port`, `username`, `password`, `remotePath`, `privateKeyPath`, `passphrase`, `agent`, `interactiveAuth`, `algorithms`, `sshConfigPath`, `sshCustomParams`, `hop`, `secure` (`false`/`true`/`"control"`/`"implicit"`), `secureOptions`, `passive`, `filePerm`, `dirPerm`, `uploadOnSave`, `useTempFile`, `openSsh`, `downloadOnOpen` (`false`/`true`/`"confirm"`), `ignore`, `ignoreFile`, `watcher`, `syncOption`, `remoteTimeOffsetInHours`, `remoteExplorer.filesExclude`, `concurrency`, `connectTimeout`, `limitOpenFilesOnRemote`.

- Defaults: SFTP port 22, FTP port 21 (implicit FTPS 990), concurrency 4 (FTP is forced to 1), connect timeout 10000 ms, `remoteTimeOffsetInHours: 0`.
- A config can be a single object or an array. Each array item is an independent configuration mapped to a local directory via `context`. The contents of the `context` directory map directly to the `remotePath` root (e.g. `context: "./3.us-1/"` + `remotePath: "/home/ubuntu/server/"` maps `./3.us-1/agent/a` to `/home/ubuntu/server/agent/a`). There is **no `profiles` / `defaultProfile` concept**; those old fields are ignored as unknown fields.
- `privateKeyPath` and `ignoreFile` relative paths resolve against the workspace root; `agent` values starting with `$` expand environment variables.
- The VS Code-specific `remote` (remotefs) field is rejected with a clear message.

### Credentials

Missing passwords, `passphrase: true` and interactive-auth prompts use Winc's input dialog and are cached only in memory for the life of the plugin process. Credentials are never written back to `sftp.json` or included in logs. If a background operation (auto upload/watch) needs a credential that was never entered in this session, it fails with an explanation instead of prompting.

### Permissions

The manifest requests the minimum:

- **file access `scope: "all"`** for workspace files plus private keys, `~/.ssh/config` and absolute `ignoreFile` paths outside the workspace;
- **process permission for the plugin binary** (`${plugin:dir}/.winc-bin/winc-sftp` and `.exe`), required because Winc checks that the activation permission covers `main.command` for every declared platform;
- **process permission for `git`**, declared for Upload Changed Files running local `git status` / on-demand `git rev-parse`;
- **process permission for `ssh`**, used only by Open SSH in Terminal via `winc/openTerminal` (requires Winc's terminal module to be enabled);
- **no `terminals` permission**: the plugin only opens/controls its own SSH terminal and never calls `winc/listTerminals` or `winc/pasteTerminalText`, so it does not need access to other terminal tabs.

## How activation and visibility work

- The remote explorer is a **normal tab page** with no sidebar icon button. Right-click the folder corresponding to a configuration (`context` directory or a child) and choose **`SFTP: Remote Explorer`**; the plugin calls `winc/showPage` to open and target that configuration.
- All menus are gated by `when.projectFiles: [".winc/sftp.json", ".vscode/sftp.json"]`, so they only appear in configured projects; the manifest declares **no `main.documents`**, so no process starts in unrelated projects.
- **Local workspaces only**: in Winc SSH remote workspaces the plugin does not load configuration, show the status bar, or register file watchers; all runtime actions are rejected and restored/open pages show a local-workspace-only notice. A manifest-level switch will be added independently once Winc supports it (issue #3514).
- After first use in a configured project, the process stays alive through its `winc/watchFiles` subscription and the status bar work indicator, enabling save auto-upload and watching.
- `winc/showPage` is available since Winc `v0.4.1-nightly.4` (capabilities revision 48); the manifest therefore requires `>=0.4.1-nightly.4` and does not support older Winc versions.

## Commands and UI

- **Context menus** (gated by config presence):
  - **File**: Upload, Download, Force Upload, Force Download, Diff with Remote (resolved from the file's configuration).
  - **Folder**: Upload, Download, Sync, plus configuration-level actions: `SFTP: Remote Explorer`, `SFTP: Upload Changed Files`, `SFTP: Open SSH Terminal`, `SFTP: Test Connection` (resolved from the clicked path's configuration; opening SSH terminal for a non-SFTP configuration shows a clear error).
  - **Project** (global / traversal): `SFTP: Edit Configuration`, Upload/Download Project, `SFTP: Upload Changed Files` (iterates all configurations and checks only each configuration's local `context` directory for Git changes), three Sync directions, Cancel All Transfers.
- **SFTP Commands page** (`page:liux.sftp.actions`): context-free global action buttons (config, upload/download, sync, changed files, cancel, auto-upload toggle, refresh remote), also in the command palette.
- **Remote explorer** (`page:liux.sftp.remote`): opened from folder menu `SFTP: Remote Explorer`; header configuration selector when multiple configs exist, path, refresh/upload/new file/new folder; native tree with expand/collapse, selection and keyboard navigation; selected-item action bar (download/open/diff/delete, upload-to-folder for directories); inline confirm bars; drag-and-drop local files onto the page (uploads to the selected folder or remote root); pagination via “Show more”.
- **SFTP Output page** (`page:liux.sftp.log`): connection/transfer log (debug details when enabled).
- **Status bar**: persistent work-state indicator (Idle / Uploading / Downloading / Syncing / Deleting); clicking it opens the remote explorer where `winc/showPage` is supported. The plugin stays resident in configured projects via a file-watch subscription.

### Differences from the VS Code extension

- Per-row right-click menus do not exist in Winc pages; selecting a tree item shows its actions in the footer bar.
- Some Winc dialogs (input, pick, choose file, open file, diff, terminal, show page) are only allowed within a short window after a user action and consume that interaction. The plugin therefore uses inline confirmations in the remote explorer and at most one dialog per action.
- `remote` (VS Code `remotefs.remote` reference) is not supported; `profiles` / `defaultProfile` are removed (ignored as unknown fields).
- Local Winc workspaces only; in Winc SSH remote workspaces the runtime does not enable the plugin (no config/status/watcher, actions rejected, pages show a local-workspace-only notice); manifest-level limiting awaits Winc issue #3514.
- FTP cannot copy symlinks, and `SITE CHMOD`/`MFMT` are best-effort and degrade with a log line when the server refuses them.
- Emoji/pictographic names, file names containing newlines or path traversal segments are rejected or sanitized.


### Makefile

```bash
make            # build all platforms for this host (Linux: linux + windows; macOS: macos + linux + windows)
make windows    # Windows x64 only -> .winc-bin/winc-sftp.exe, dist/windows-x64/winc-sftp.exe
make linux      # Linux x64 only   -> .winc-bin/winc-sftp, dist/linux-x64/winc-sftp
make macos      # macOS x64 + arm64 (native on macOS; from Linux needs an Apple SDK via SDKROOT/DEVELOPER_DIR)
make test       # cargo test
make check      # cargo check
make plugin-check
make clean
```

Variables can be overridden, e.g. `make windows ZIG=/path/to/zig` or `make PLATFORMS="linux windows"`.
`dist/` holds per-platform release artifacts; `.winc-bin/` holds the binaries used by Winc when loading the plugin folder for development.

## Testing

```bash
cd plugins/sftp
cargo test
```

End-to-end tests run the plugin binary against a mock Winc JSON-RPC host, a local Paramiko SFTP server (password/key auth) and pyftpdlib FTP/FTPS servers (plain, explicit and control-only TLS):

```bash
python3 -m pip install --target /tmp/sftp-test-deps pyftpdlib pyopenssl
PYTHONPATH=/tmp/sftp-test-deps python3 tests/integration_test.py
```

The test harness requires `paramiko` (system package or `pip install --target` alongside pyftpdlib), `openssl` for the FTPS certificate, and `git`.

## Building and release

`scripts/build.sh` builds the release binary for the current platform and copies it to `.winc-bin/winc-sftp` (`.exe` on Windows). To cross-build Windows x64 from Linux/macOS install `zig` and `cargo-zigbuild`, then run `./scripts/build-windows.sh` (`cargo zigbuild --release --target x86_64-pc-windows-gnu`). `.winc-bin/`, `dist/`, `target/` and `release/` are local outputs and are not committed.

The plugin lives at `plugins/sftp/` and follows the Winc plugin repository layout. GitHub Actions workflow (`.github/workflows/sftp.yml`):

- **Pull requests**: changes to `plugins/sftp/**` or the related CI script/workflow run `scripts/check-locales.py`, `cargo test --locked`, `cargo build --release --locked` and `winc plugin check` on Ubuntu x64; the build matrix compiles the four Linux/Windows targets on native runners while both macOS x64/arm64 targets are cross-compiled sequentially on one `macos-latest` Apple Silicon runner (avoiding two scarce ARM64 runner slots), packaging `sftp-<platform>.zip` for each target (the ZIP root contains `winc-sftp` / `winc-sftp.exe` directly, matching Winc's unpack into `.winc-bin`).
- **Automatic release (no manual tag)**: bump `version` in `plugins/sftp/plugin.json`, update `CHANGELOG.md` and push `master`. Master pushes only listen to `plugins/sftp/plugin.json` (ordinary source/docs pushes do not trigger the full build), so a version change triggers the workflow and builds the six platform ZIPs; if tag `sftp-v<version>` does not exist, the `release` job runs `plugins/sftp/scripts/update-binaries.py` to write `main.binaries` (URL `https://github.com/lx0758/Winc-Plugins/releases/download/sftp-v<version>/sftp-<platform>.zip`, SHA-256 and size), commits `plugin.json` back to `master` with `[skip ci]`, then creates tag `sftp-v<version>` on that auto-commit and creates the GitHub Release with all six ZIPs. The tag therefore always points to the commit containing `main.binaries`; when the tag already exists, the release job skips and asks you to bump the version. When Winc installs/updates the plugin from Git, it downloads the ZIP for the local platform, verifies its size and SHA-256 and unpacks it into `.winc-bin/`.
- Committing `plugin.json` and creating the tag require **Settings → Actions → General → Workflow permissions → Read and write permissions**; build/release uses the built-in `github.token`. After a successful release, the `registry-pr` job uses repository secret `GHP_TOKEN` to automatically create or update the `DEEIX-AI/winc-registry` registration PR (PAT must be able to push your fork); when the tag already exists (release skipped), `workflow_dispatch` (or a `plugin.json` push) still runs it to create/update the PR and skips when already up to date. Alternatively, download the Release assets and run the script manually:
  `python3 plugins/sftp/scripts/update-binaries.py --tag sftp-v0.1.0 --dir <zip directory> --repo lx0758/Winc-Plugins`.

## Data access

This plugin only reads and writes files in the open workspace and the configured remote server (SFTP/FTP/FTPS). It reads the SFTP configuration (`.winc/sftp.json` / `.vscode/sftp.json`), optional private keys / SSH config files and credentials you enter; credentials stay in memory for the life of the plugin process and are never written to disk or logs. It starts `git` and `ssh` only for the explicit Git-changes upload and Open SSH in Terminal actions. No telemetry or external data is collected.

## License and third-party notices

This plugin is MIT licensed (see `LICENSE`). It vendors:

- `crates/winc-plugin` — MIT, Copyright (c) 2026 DEEIX-AI (see `crates/winc-plugin/LICENSE-WINC-PLUGINS`)
- `vendor/suppaftp` (patched to add `into_secure_control_only`) — MIT OR Apache-2.0, Copyright (c) 2015 The rust-ftp Developers / Christian Visintin (see `vendor/suppaftp/LICENSE-MIT` and `LICENSE-APACHE`)
