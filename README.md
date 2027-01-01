# Winc Plugins

Personal [Winc](https://github.com/DEEIX-AI/Winc) plugin repository arranged as a multi-plugin workspace following the Winc Registry layout. Each plugin is an independent module under `plugins/<name>/` with its own manifest, version, dependencies, documentation, license, release workflow and Winc Registry registration file. Adding or releasing one plugin does not affect the versions or release cadence of others.

## Plugins

| Plugin | ID | Directory | Description |
| --- | --- | --- | --- |
| [SFTP](plugins/sftp/README.md) | `liux.sftp` | `plugins/sftp/` | Upload on save, upload/download, directory sync, Git-changed-file upload, remote explorer and diff over SFTP, FTP and FTPS |

Plugin features, configuration, commands, permissions, data access, tests and build steps are documented in each plugin's own README; this file only covers repository-wide conventions.

## Repository layout

```text
.
├── AGENTS.md                         # Agent rules, including release authorization
├── README.md / README.zh-CN.md       # Repository overview (this file)
├── .agents/skills/winc-plugin-release/ # Project skill for authorized releases & Registry PRs
├── .github/workflows/<plugin>.yml    # Per-plugin CI/release workflow
├── openspec/                         # OpenSpec specs and change tracking
└── plugins/
    └── <plugin>/                     # One independent Winc plugin
        ├── plugin.json               # Manifest (id, version, winc range, permissions, ...)
        ├── README.md                 # Default (English) plugin documentation
        ├── README.zh-CN.md           # Optional localized documentation
        ├── CHANGELOG.md              # Version history
        ├── LICENSE                   # Plugin-specific license
        ├── locales/                  # Optional UI strings
        ├── src/, tests/, scripts/    # Source, tests and scripts for code plugins
        └── ...
```

Conventions:

- Each plugin directory is self-contained: files it references (icons, locales, scripts, licenses, etc.) must live inside that directory, not outside it.
- `plugin.json` is the source of truth for the plugin version and capabilities; `README.md` documents behavior, dependencies, usage and data access; `CHANGELOG.md` records version changes; `LICENSE` declares the plugin license.
- All plugins follow the [Winc plugin spec v1](https://github.com/DEEIX-AI/winc-registry/blob/main/docs/plugins/README.md) and the [Winc Registry contributing guide](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.md).
- Code plugins keep their complete source in this repository under the plugin directory, build platform binaries in GitHub Actions from that source, and list the Release asset URL, SHA-256 and size for each target in `main.binaries`.
- Behavior changes should be tracked in `openspec/` and covered by tests and documentation inside the plugin directory.

## Installation and usage

### From the Winc Marketplace

Once a plugin is registered in [Winc Registry](https://github.com/DEEIX-AI/winc-registry), search for it in Winc's plugin marketplace. Check the plugin's `plugin.json` and README for its minimum Winc version, supported platforms, and marketplace requirements for community code plugins.

### From Git

In Winc's plugin installation UI, choose `https://github.com/lx0758/Winc-Plugins`. Winc resolves the plugin directory from each `plugin.json`, downloads the platform binary archive for `main.binaries` from the matching GitHub Release, verifies its size and SHA-256, and unpacks it. Different plugins in this repository have independent versions, tags and Releases, so they can be installed and updated separately.

### Development

Enter the target plugin directory and follow its README to build local outputs, then use **Load Development Plugin** in Winc and select the corresponding `plugins/<plugin>/` directory. Build and test commands differ per plugin (for example, the [SFTP plugin](plugins/sftp/README.md) uses Rust/Cargo and a `Makefile`); there is no single repository-wide build.

## Releasing a new version

Each plugin has its own `plugin.json` version, `CHANGELOG.md`, tag namespace `<plugin>-v<version>`, workflow `.github/workflows/<plugin>.yml`, and Winc Registry registration file `plugins/<plugin-id>.toml` (in the `winc-registry` repository). Changes under one plugin directory only require bumping that plugin's version; other plugins are unaffected.

Typical release flow (see each plugin's README and workflow for platform-specific details):

1. Bump `version` in that plugin's `plugin.json` (and applicable manifest/lock files), update its `CHANGELOG.md`, then commit and push to `master`.
2. That plugin's `.github/workflows/<plugin>.yml` listens for changes to `plugins/<plugin>/plugin.json` and runs tests, platform builds (producing per-platform ZIPs for code plugins), and the `release` job.
3. When tag `<plugin>-v<version>` does not exist yet, the `release` job writes asset URLs, SHA-256 digests and sizes for all targets into `main.binaries` in `plugin.json`, commits that change back to `master` with `[skip ci]`, then creates tag `<plugin>-v<version>` and the GitHub Release with all assets at that auto-commit.
4. The tag therefore **always points to the commit containing `main.binaries`**; use that tag's commit SHA as `commit` in the Winc Registry registration file. If the tag already exists, `release` skips and asks you to bump the version; never move or overwrite a published tag/Release.
5. Workflows use the built-in `github.token`; repository **Settings → Actions → General → Workflow permissions** must allow **Read and write permissions** (`release` explicitly requests `contents: write`). No `GHP_TOKEN` is needed. Docs/CI-only commits may add `[skip ci]` to avoid triggering builds.

Adding a new plugin: create `plugins/<plugin>/` with its manifest, README, LICENSE and CHANGELOG, copy an existing `.github/workflows/<plugin>.yml` as a template and replace the plugin path, artifact names and tag prefix as commented, and add the plugin to the table at the top of this file.

### Release authorization (Agent rule)

- Without explicit authorization from the user in the current conversation, an Agent **must not** bump plugin versions, push commits that trigger releases, create tags/Releases, modify `main.binaries`, or create/update a Winc Registry PR; see [`AGENTS.md`](AGENTS.md) at the repository root.
- CI workflows only build and create the GitHub Release; they **never create or update a Winc Registry PR automatically**.
- After authorization, follow the project skill [`.agents/skills/winc-plugin-release/SKILL.md`](.agents/skills/winc-plugin-release/SKILL.md) for the release and, if also authorized, the manual Registry PR submission.

## Publishing to Winc Registry

Winc Registry PRs are submitted manually after explicit user authorization using the project skill [`.agents/skills/winc-plugin-release/SKILL.md`](.agents/skills/winc-plugin-release/SKILL.md) and its bundled script `.agents/skills/winc-plugin-release/scripts/publish-registry-pr.py`:

- Uses the locally logged-in `gh` CLI (`repo` scope is enough; the `GHP_TOKEN` secret is no longer needed);
- The script forks/syncs `DEEIX-AI/winc-registry`, writes or updates `plugins/<plugin-id>.toml` on branch `plugin/<plugin-id>`, and creates or updates the PR;
- Before creating a PR it checks upstream registered version/commit, the same version with a different commit, and other open PRs touching the same registration file to avoid duplicates or overwriting published versions;
- The PR body follows [`references/registry-pr-template.md`](.agents/skills/winc-plugin-release/references/registry-pr-template.md) and includes the summary table, upstream commit link, review points (commands, permissions, external tools) and check results;
- PRs are reviewed and merged by Registry maintainers; checks for fork PRs may require a maintainer to approve workflows before running. `index.json` is generated by the Registry's GitHub Actions and must not be edited manually.

Generic registration template (each plugin maps to `plugins/<plugin-id>.toml` in the `winc-registry` repository; a plugin's README may include its concrete example):

```toml
repository = "lx0758/Winc-Plugins"
owner_id = 9001145
repository_id = 1517953349
path = "plugins/<plugin>"
version = "<version>"
commit = "<full commit SHA containing main.binaries>"
# Only when the plugin manifest has no categories (or an empty list):
# categories = ["<category>"]

[[authors]]
name = "<author name>"
github = "<github username>"
```

## License

Each plugin is licensed under its own `LICENSE` in its directory, with third-party notices listed in that plugin's README; different plugins may use different licenses.
