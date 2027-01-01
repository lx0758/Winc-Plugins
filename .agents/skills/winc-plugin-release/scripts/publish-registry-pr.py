#!/usr/bin/env python3
"""Open or update a Winc Registry registration PR for one plugin.

Run manually as part of the project skill `.agents/skills/winc-plugin-release`
after the user has explicitly authorized publishing and submitting the plugin.
This script is NEVER invoked automatically by CI.

Uses the `gh` CLI with the logged-in user's credentials. The token must be able
to fork/push the registry repository (normally the user's own fork) and open
pull requests against the upstream registry. Pass
--plugin-dir/--version/--tag/--commit explicitly.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import pathlib
import subprocess
import tempfile
import time
import tomllib


def run(args: list[str], *, cwd: pathlib.Path | None = None, capture: bool = False) -> str:
    result = subprocess.run(
        args,
        cwd=str(cwd) if cwd else None,
        check=True,
        text=True,
        capture_output=capture,
    )
    return result.stdout.strip() if capture else ""


def gh_json(args: list[str]) -> object:
    return json.loads(run(["gh", *args], capture=True) or "null")


def toml_quote(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def verify_release_artifacts(args: argparse.Namespace, plugin_dir: pathlib.Path) -> None:
    """Ensure the pinned commit/tag/main.binaries match a public Release."""
    release = gh_json(["api", f"repos/{args.source_repo}/releases/tags/{args.tag}"])
    if not isinstance(release, dict) or release.get("draft") is not False:
        raise SystemExit(
            f"release {args.tag} is missing or still a draft; publish a public Release before updating Registry"
        )
    assets = {}
    for asset in release.get("assets") or []:
        if isinstance(asset, dict) and isinstance(asset.get("name"), str):
            assets[asset["name"]] = asset
    manifest_b64 = run(
        [
            "gh",
            "api",
            f"repos/{args.source_repo}/contents/{plugin_dir.as_posix()}/plugin.json?ref={args.commit}",
            "--jq",
            ".content",
        ],
        capture=True,
    )
    manifest = json.loads(base64.b64decode(manifest_b64).decode("utf-8"))
    if manifest.get("version") != args.version:
        raise SystemExit(
            f"pinned commit {args.commit} has plugin version {manifest.get('version')}, expected {args.version}"
        )
    binaries = (manifest.get("main") or {}).get("binaries") or {}
    if not isinstance(binaries, dict) or not binaries:
        raise SystemExit(f"pinned commit {args.commit} does not contain main.binaries")
    for target, info in binaries.items():
        if not isinstance(info, dict):
            raise SystemExit(f"invalid main.binaries entry for {target}")
        url = str(info.get("url", ""))
        marker = f"/releases/download/{args.tag}/"
        if marker not in url:
            raise SystemExit(f"main.binaries {target} URL does not point to {args.tag}: {url}")
        name = url.rsplit("/", 1)[-1]
        asset = assets.get(name)
        if not asset:
            raise SystemExit(f"release asset {name} is missing from {args.tag}")
        if asset.get("state") not in (None, "uploaded"):
            raise SystemExit(f"release asset {name} is not uploaded (state={asset.get('state')})")
        if int(asset.get("size", -1)) != int(info.get("size", -2)):
            raise SystemExit(
                f"asset {name} size mismatch: release has {asset.get('size')}, manifest has {info.get('size')}"
            )
        digest = asset.get("digest")
        if digest and digest != f"sha256:{info.get('sha256')}":
            raise SystemExit(f"asset {name} SHA-256 mismatch: release has {digest}")
    ref = gh_json(["api", f"repos/{args.source_repo}/git/ref/tags/{args.tag}"])
    obj = ref.get("object", {}) if isinstance(ref, dict) else {}
    while isinstance(obj, dict) and obj.get("type") == "tag":
        tag_obj = gh_json(["api", f"repos/{args.source_repo}/git/tags/{obj.get('sha')}"])
        obj = tag_obj.get("object", {}) if isinstance(tag_obj, dict) else {}
    if obj.get("type") != "commit" or obj.get("sha") != args.commit:
        raise SystemExit(
            f"tag {args.tag} does not point to commit {args.commit} (found {obj.get('type')} {obj.get('sha')})"
        )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plugin-dir", required=True, help="plugin directory, e.g. plugins/sftp")
    parser.add_argument("--version", required=True)
    parser.add_argument("--tag", required=True, help="release tag, e.g. sftp-v0.1.0")
    parser.add_argument("--commit", required=True, help="full commit SHA containing main.binaries")
    parser.add_argument("--registry-repo", default="DEEIX-AI/winc-registry")
    parser.add_argument("--source-repo", default=os.environ.get("GITHUB_REPOSITORY", "lx0758/Winc-Plugins"))
    parser.add_argument("--run-url", default="")
    parser.add_argument("--author-name", default="")
    parser.add_argument("--author-github", default="")
    parser.add_argument(
        "--body-file",
        default="",
        help="optional Markdown file used as the PR body (recommended; see references/registry-pr-template.md)",
    )
    args = parser.parse_args()

    if not os.environ.get("GH_TOKEN"):
        raise SystemExit("GH_TOKEN is not set (configure repository secret GHP_TOKEN)")

    plugin_dir = pathlib.Path(args.plugin_dir)
    manifest = json.loads((plugin_dir / "plugin.json").read_text(encoding="utf-8"))
    plugin_id = manifest["id"]
    manifest_version = manifest["version"]
    if manifest_version != args.version:
        raise SystemExit(
            f"version mismatch: plugin.json has {manifest_version}, expected {args.version}"
        )
    folder = plugin_dir.name
    expected_tag = f"{folder}-v{args.version}"
    if args.tag != expected_tag:
        raise SystemExit(f"tag mismatch: got {args.tag}, expected {expected_tag}")

    source_owner = args.source_repo.split("/", 1)[0]
    author_name = args.author_name or source_owner
    author_github = args.author_github or source_owner

    # Refuse to touch the registry PR unless the pinned commit and all
    # main.binaries assets correspond to a public, downloadable Release.
    verify_release_artifacts(args, plugin_dir)

    # Configure git to authenticate with gh using GH_TOKEN.
    run(["gh", "auth", "setup-git"])

    # Resolve the caller (fork owner) and ensure a fork of the registry exists.
    fork_owner = run(["gh", "api", "user", "--jq", ".login"], capture=True)
    upstream_name = args.registry_repo.split("/", 1)[1]
    fork_repo = f"{fork_owner}/{upstream_name}"
    probe = subprocess.run(
        ["gh", "api", f"repos/{fork_repo}"],
        text=True,
        capture_output=True,
    )
    if probe.returncode != 0:
        print(f"creating fork {fork_repo} of {args.registry_repo}")
        # 提供仓库参数时 gh 不支持 --remote；只用 --clone=false 即可创建服务端 fork。
        run(["gh", "repo", "fork", args.registry_repo, "--clone=false"])
        for _ in range(30):
            probe = subprocess.run(
                ["gh", "api", f"repos/{fork_repo}"],
                text=True,
                capture_output=True,
            )
            if probe.returncode == 0:
                break
            time.sleep(2)
        if probe.returncode != 0:
            raise SystemExit(f"fork {fork_repo} did not become available: {probe.stderr.strip()}")

    source_meta = gh_json(["api", f"repos/{args.source_repo}"])
    assert isinstance(source_meta, dict)
    owner_id = source_meta["owner"]["id"]
    repository_id = source_meta["id"]

    with tempfile.TemporaryDirectory(prefix="winc-registry-") as temp:
        temp_dir = pathlib.Path(temp)
        repo = temp_dir / "registry"
        run(["git", "clone", "--quiet", f"https://github.com/{fork_repo}.git", str(repo)])
        run(["git", "remote", "add", "upstream", f"https://github.com/{args.registry_repo}.git"], cwd=repo)
        run(["git", "fetch", "--quiet", "upstream", "main"], cwd=repo)

        actor = os.environ.get("GITHUB_ACTOR") or fork_owner
        actor_id = os.environ.get("GITHUB_ACTOR_ID")
        email = (
            f"{actor_id}+{actor}@users.noreply.github.com"
            if actor_id
            else f"{actor}@users.noreply.github.com"
        )
        run(["git", "config", "user.name", actor], cwd=repo)
        run(["git", "config", "user.email", email], cwd=repo)

        branch = f"plugin/{plugin_id}"
        run(["git", "checkout", "--quiet", "-B", branch, "upstream/main"], cwd=repo)

        registration = pathlib.Path("plugins") / f"{plugin_id}.toml"
        upstream_file = subprocess.run(
            ["git", "show", f"upstream/main:{registration.as_posix()}"],
            cwd=str(repo),
            capture_output=True,
            text=True,
        )
        existed = upstream_file.returncode == 0

        # 先检查上游是否已经收录当前版本，避免重复 PR 或产生违规的同版本改提交。
        if existed:
            try:
                upstream_reg = tomllib.loads(upstream_file.stdout)
            except tomllib.TOMLDecodeError as exc:
                raise SystemExit(f"upstream {registration} is not valid TOML: {exc}")
            upstream_version = str(upstream_reg.get("version", ""))
            upstream_commit = str(upstream_reg.get("commit", ""))
            if upstream_version == args.version:
                if upstream_commit == args.commit:
                    print(
                        f"{plugin_id} {args.version} is already registered upstream at {args.commit}; skipping PR"
                    )
                    return
                raise SystemExit(
                    f"{plugin_id} version {args.version} is already registered upstream at "
                    f"commit {upstream_commit}, not {args.commit}; bump version before releasing"
                )

        # 检查打开中的 PR 是否已有其他分支修改同一个注册文件（避免重复 PR）。
        open_prs = gh_json(
            ["api", f"repos/{args.registry_repo}/pulls?state=open&per_page=100"]
        )
        same_branch_pr = None
        conflicts = []
        if isinstance(open_prs, list):
            for pr in open_prs:
                number = pr.get("number")
                if not isinstance(number, int):
                    continue
                files = gh_json(
                    [
                        "api",
                        f"repos/{args.registry_repo}/pulls/{number}/files?per_page=100",
                    ]
                )
                if not isinstance(files, list):
                    continue
                if not any(
                    isinstance(f, dict) and f.get("filename") == registration.as_posix()
                    for f in files
                ):
                    continue
                head = pr.get("head") or {}
                head_repo = head.get("repo") or {}
                head_owner = head_repo.get("owner") or {}
                head_owner_login = head_owner.get("login", "")
                head_ref = head.get("ref", "")
                url = pr.get("html_url", f"PR #{number}")
                if head_owner_login == fork_owner and head_ref == branch:
                    same_branch_pr = {"number": number, "url": url}
                else:
                    conflicts.append(f"{url} ({head_owner_login}:{head_ref})")
        if conflicts:
            raise SystemExit(
                "an open winc-registry PR already modifies "
                f"{registration.as_posix()}: {', '.join(conflicts)}; "
                "merge/close it or update manually before creating another PR"
            )

        categories = manifest.get("categories")
        lines = [
            f"repository = {toml_quote(args.source_repo)}",
            f"owner_id = {owner_id}",
            f"repository_id = {repository_id}",
        ]
        if isinstance(categories, list) and categories:
            cats = ", ".join(toml_quote(str(c)) for c in categories)
            lines.append(f"categories = [{cats}]")
        lines += [
            f"path = {toml_quote(plugin_dir.as_posix())}",
            f"version = {toml_quote(args.version)}",
            f"commit = {toml_quote(args.commit)}",
            "",
            "[[authors]]",
            f"name = {toml_quote(author_name)}",
            f"github = {toml_quote(author_github)}",
            "",
        ]
        target = repo / registration
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("\n".join(lines), encoding="utf-8")
        run(["git", "add", registration.as_posix()], cwd=repo)

        unchanged = (
            subprocess.run(
                ["git", "diff", "--cached", "--quiet"],
                cwd=str(repo),
            ).returncode
            == 0
        )
        if unchanged:
            print(f"registry registration already up to date for {plugin_id} {args.version}")
            return

        action = "Update" if existed else "Add"
        title = f"{action} {plugin_id} {args.version}"
        run(["git", "commit", "-q", "-m", title], cwd=repo)
        run(
            ["git", "push", "--quiet", "--force", "origin", f"HEAD:refs/heads/{branch}"],
            cwd=repo,
        )

        body_path = temp_dir / "pr-body.md"
        release_url = (
            f"https://github.com/{args.source_repo}/releases/tag/{args.tag}"
        )
        if args.body_file:
            provided = pathlib.Path(args.body_file)
            if not provided.is_file():
                raise SystemExit(f"PR body file not found: {provided}")
            body_path.write_text(provided.read_text(encoding="utf-8"), encoding="utf-8")
        else:
            lines = [
                f"## {title}",
                "",
                f"- Plugin ID: `{plugin_id}`",
                f"- Version: `{args.version}`",
                f"- Repository: `{args.source_repo}`",
                f"- Path: `{plugin_dir.as_posix()}`",
                f"- Commit: `{args.commit}`",
                f"- Release: {release_url}",
            ]
            if args.run_url:
                lines.append(f"- CI build: {args.run_url}")
            lines += [
                "",
                "`main.binaries` in the pinned commit contains the release asset URLs,",
                "SHA-256 digests and sizes for all targets. See the plugin README for",
                "permissions and data-access details.",
                "",
            ]
            body_path.write_text("\n".join(lines), encoding="utf-8")

        head = f"{fork_owner}:{branch}"
        if same_branch_pr is None:
            # 同一分支的旧 PR 若已关闭但未合并（例如重发同版本前手动关闭），
            # 重新打开它并在更新分支后沿用，避免创建重复 PR。
            branch_prs = gh_json(
                [
                    "pr",
                    "list",
                    "--repo",
                    args.registry_repo,
                    "--head",
                    head,
                    "--state",
                    "all",
                    "--json",
                    "number,url,state,mergedAt",
                ]
            )
            if isinstance(branch_prs, list):
                for pr in branch_prs:
                    if pr.get("state") == "CLOSED" and not pr.get("mergedAt"):
                        number = pr.get("number")
                        url = pr.get("url", f"PR #{number}")
                        if isinstance(number, int):
                            # Use REST directly: `gh pr reopen/edit` queries
                            # organization fields that need extra token scopes.
                            run(
                                [
                                    "gh",
                                    "api",
                                    "--method",
                                    "PATCH",
                                    f"repos/{args.registry_repo}/pulls/{number}",
                                    "-f",
                                    "state=open",
                                ]
                            )
                            same_branch_pr = {"number": number, "url": url}
                            break
        if same_branch_pr is not None:
            number = same_branch_pr["number"]
            # `gh pr edit` uses GraphQL and fails for tokens without read:org;
            # the REST PATCH endpoint only needs repo access.
            run(
                [
                    "gh",
                    "api",
                    "--method",
                    "PATCH",
                    f"repos/{args.registry_repo}/pulls/{number}",
                    "-f",
                    f"title={title}",
                    "-F",
                    f"body=@{body_path}",
                ]
            )
            print(f"updated registry PR: {same_branch_pr['url']}")
        else:
            url = run(
                [
                    "gh",
                    "pr",
                    "create",
                    "--repo",
                    args.registry_repo,
                    "--base",
                    "main",
                    "--head",
                    head,
                    "--title",
                    title,
                    "--body-file",
                    str(body_path),
                ],
                capture=True,
            )
            print(f"created registry PR: {url}")


if __name__ == "__main__":
    main()
