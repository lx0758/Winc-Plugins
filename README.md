# Winc Plugins

Personal [Winc](https://github.com/DEEIX-AI/Winc) plugin repository. Plugins live under `plugins/<name>/`, following the Winc Registry repository layout.

## Plugins

| Plugin | ID | Description |
| --- | --- | --- |
| [SFTP](plugins/sftp/README.md) | `liux.sftp` | Upload on save, upload/download, directory sync, Git-changed-file upload, remote explorer and diff over SFTP, FTP and FTPS |

## Install

- **Winc Market**: once registered in [Winc Registry](https://github.com/DEEIX-AI/winc-registry), search for `SFTP` in Winc's plugin marketplace (this plugin requires Winc `>=0.4.1-nightly.4`; community code plugins appear in Winc newer than `0.4.0`).
- **From Git**: choose `https://github.com/lx0758/Winc-Plugins` in Winc's plugin install; `main.binaries` in the manifest downloads the ZIP for your platform from this repository's GitHub Release and verifies its size and SHA-256.
- **Development**: build the binary under `plugins/sftp`, then use Winc's Load Development Plugin on `plugins/sftp`; see the plugin [README](plugins/sftp/README.md).

## Release

Each plugin has its own manifest version, changelog, tag namespace and workflow:

- Plugin directory: `plugins/<folder>/` (currently only `plugins/sftp/`).
- Plugin version: `version` in `plugins/<folder>/plugin.json`.
- Release tag: `<folder>-v<version>`, e.g. `sftp-v0.1.0`; a future plugin uses `<new-plugin>-v<version>`.
- Workflow: `.github/workflows/sftp.yml` listens on `master` only to `plugins/sftp/plugin.json` (release version bumps hit it; ordinary source/docs pushes skip the six-platform build), listens on PRs to `plugins/sftp/**` plus the related workflow/script for validation builds, and supports `workflow_dispatch`; no manual tag push is needed. It is commented as a reference template for future plugins (auto-commit, auto-tag, permissions, ZIP layout, Python heredoc env pitfalls). For a new plugin copy it as `<new-plugin>.yml` and replace paths/tag prefix. Linux/Windows use native matrices; both macOS x64/arm64 targets are built sequentially on one `macos-latest` job to avoid waiting for two scarce ARM64 macOS runners.
- Winc Registry: each plugin has its own registration file `plugins/<plugin id>.toml` with its own `path/version/commit`; plugins in the same repository can point to different commits and different release tags.

To release one plugin, bump only its directory's `version` and `CHANGELOG.md` and push `master` — **no manual tag is needed**:

1. `test`, `build` and `macos` build the plugin's six platform ZIPs;
2. if `sftp-v<version>` does not exist, `release` runs `update-binaries.py` to write `main.binaries` into `plugin.json`, creates a `[skip ci]` commit and pushes it back to `master`;
3. it creates tag `sftp-v<version>` on that auto-commit and creates the GitHub Release with all six ZIPs.

The tag therefore always points to the commit containing `main.binaries`; use that tag's commit SHA in the Winc Registry registration. If the tag already exists, `release` skips and tells you to bump the version; docs/CI-only commits can add `[skip ci]`. Registry reviews each plugin path independently: only changes under a plugin directory require bumping that plugin's version.

## Publish to Winc Registry

After a successful release, the workflow automatically runs the `registry-pr` job: using repository secret `GHP_TOKEN`, `.github/scripts/publish-registry-pr.py` forks/syncs `DEEIX-AI/winc-registry`, writes or updates `plugins/liux.sftp.toml` on branch `plugin/liux.sftp`, and opens a PR against `DEEIX-AI/winc-registry` (or updates an existing open PR from that branch). `GHP_TOKEN` must be able to push your `winc-registry` fork and open PRs (typically a classic PAT with `repo` scope, or a fine-grained PAT with Contents + Pull requests write on the fork). Before opening a PR the script checks upstream: same version+commit already registered -> skip; same version with a different commit -> fail asking for a version bump; an open PR from another branch touching the same registration file -> fail clearly to avoid duplicates. Even when the tag already exists (release skipped), `workflow_dispatch` (or a `plugin.json` push) still runs this job to create/update the PR.

The generated registration file is equivalent to this template (manual PR remains possible):

```toml
repository = "lx0758/Winc-Plugins"
owner_id = 9001145
repository_id = 1517953349
categories = ["tools"]
path = "plugins/sftp"
version = "0.1.0"
commit = "<full commit SHA containing main.binaries>"

[[authors]]
name = "liux"
github = "lx0758"
```

- `path` must be `plugins/sftp`.
- Use the `master` commit that contains the complete `main.binaries` for `commit`.
- The automatic PR body links the Release and the GitHub Actions build run; include those links when submitting manually.
- Community updates are submitted by PR updating `version` and `commit`.

## License

Each plugin is licensed under its own `LICENSE` (the SFTP plugin is MIT).
