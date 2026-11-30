---
name: Mango MCP Release
description: Use when choosing a mango-mcp version tag, preparing or validating a release, bumping serverInfo/PKGBUILD, or regenerating the MangoWC patch. Covers the v<arch>.<corr>.<mangowc> scheme and the PKGBUILD self-reference trap.
---

# Mango MCP release and versioning

## Version format

Tags use five numeric components:

```text
v<ARCH>.<CORR>.<MANGO_MAJOR>.<MANGO_MINOR>.<MANGO_PATCH>
```

- `ARCH`: MCP architecture generation. One integer, currently `1`. Bump it when
  the agent protocol, tool surface, security model or other externally visible
  contract changes incompatibly.
- `CORR`: correction counter, exactly two zero-padded digits (`00`..`99`).
  Increment for fixes, backward-compatible features and MangoWC rebases.
  It is a **monotonic counter per `ARCH`**: never reset it when the MangoWC
  base changes. Reset to `00` only when `ARCH` changes.
- `MANGO_*`: the exact MangoWC version the C patch targets, e.g. `0.19.6`.
  Read it from the real patch base (`AGENTS.md`, `.github/workflows/e2e.yml`,
  upstream tag), never guess.

Examples:

| Situation | Tag |
|---|---|
| First release, MCP arch 1, MangoWC 0.19.6 | `v1.00.0.19.6` |
| Fix on the same base | `v1.01.0.19.6` |
| Rebase to MangoWC 0.20.0 (CORR keeps counting) | `v1.02.0.20.0` |
| Architecture change (CORR resets) | `v2.00.0.20.0` |

The first release under this scheme is `v1.00.0.19.6`.

Rules:

- Tags carry the `v` prefix; `serverInfo.version` and `PKGBUILD pkgver` do not
  (e.g. `1.00.0.19.6`).
- Never move, delete or reuse a tag. `v0.1.0` is legacy and stays as-is.
- The release workflow triggers on `v*`, so the new scheme works unchanged.
- Do not tag without explicit user approval.

## Repository layout

- `agent/` — editable C sources for the compositor module.
- `patches/mango-hooks.patch` — minimal upstream hooks only.
- `scripts/apply-patch.sh` — copy `agent/` and apply the hooks to a checkout.
- `scripts/build-combined-patch.sh` — produce the release
  `mango-agent-control.patch`; the file is not tracked.

## Preconditions

- `main` CI is green: Go job (`vet`, `test`, `build`, hook budget) and the
  Headless E2E job, including `nix build .#mango` on the pinned MangoWC.
- Locally: `go vet ./...`, `go test ./...`, `./mcp-mango/test/e2e.sh`,
  `scripts/check-hooks.sh`, `scripts/apply-patch.sh` on a clean checkout of the
  pinned upstream tag, and `scripts/build-combined-patch.sh` followed by
  `git apply --check` of the generated `mango-agent-control.patch`.
- The `MANGO_*` components match the actual patch base.

## Release checklist

1. If the MangoWC base changed, do this first: update the pin in
   `.github/workflows/e2e.yml`, `.github/workflows/release.yml`, `AGENTS.md`,
   `README.md`, `README.es.md`; adapt `patches/mango-hooks.patch` and the C in
   `agent/`; rebuild and run the E2E.
2. Propose the next version to the user and get approval.
3. Bump the version in:
   - `mcp-mango/main.go` (`serverVersion` constant used by `initialize`).
   - `PKGBUILD` (`pkgver`).
   - Docs or badges that name the current version.
4. Keep `PKGBUILD` self-reference-safe. Prefer the git tag source:
   ```sh
   source=("$pkgname::git+https://github.com/k4wai1/mango-mcp.git#tag=v$pkgver")
   sha256sums=('SKIP')
   makedepends=('go' 'git')
   ```
   With a `.git` checkout, `go build -buildvcs=true` embeds `vcs.revision`.
   The tag must exist for `makepkg`, but it does not create a hash cycle.
   If you keep the tarball source, compute its sha256 only after the tag exists
   (post-tag commit or AUR repo), never inside the tagged commit.
5. Commit the bump, then create and push the tag:
   ```sh
   git tag vX.Y.Z.A.B
   git push origin main vX.Y.Z.A.B
   ```
6. Verify the release:
   - Release workflow success; assets are `mcp-mango-linux-amd64`,
     `mcp-mango-linux-arm64`, `SHA256SUMS`, the patch, LICENSE and READMEs.
   - `sha256sum --ignore-missing -c SHA256SUMS`.
   - `file` says statically linked and `ldd` says not a dynamic executable.
   - `go version -m` shows `CGO_ENABLED=0`, `GOAMD64=v1`, unchanged dependency
     hashes, and `vcs.revision` equal to the tag commit.
   - `tools/list` returns the 14 tools sorted by name, identical to a local
     build.
   - E2E passes on the tagged commit (strict mode when the runner supports it).
7. Report tag, release URL, commit, asset hashes and any skipped check.

## Notes

- The five-component tag is not semver, so Go's `mod` line in `go version -m`
  may show a pseudo-version or `(devel)`; the authoritative audit field is
  `vcs.revision`.
- Never commit `src/`, `goal.md`, logs, build outputs or local binaries.
- Keep upstream hooks minimal; `scripts/check-hooks.sh` must stay far below 100.
- The compositor is distributed as the `agent/` sources plus
  `patches/mango-hooks.patch` (and `scripts/apply-patch.sh`); releases also
  attach a generated single-file `mango-agent-control.patch`. Only `mcp-mango`
  ships prebuilt static binaries.
