# Shared build cache for agents and worktrees

Several agents (and humans) building LogNotes in parallel worktrees each pay a full Qt/cargo build
unless they share a cache. Two options, cheapest first. Neither changes the repo; both are per
machine, opt-in, and safe to undo by unsetting the variables.

## Option 1: one shared `CARGO_TARGET_DIR` (simplest, biggest win)

Point every worktree of this repo at the same target directory. The second worktree then reuses
the first one's compiled dependencies and only rebuilds what its diff touches.

Linux (per shell, or in your shell profile):

```bash
export CARGO_TARGET_DIR="$HOME/.cache/lognotes-target"
```

Windows (PowerShell, per session; add to your profile to keep it):

```powershell
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\lognotes-target"
```

Caveats, honestly:

- Cargo locks the target directory per build: two builds at the same moment queue instead of
  running in parallel. Sequential agent work is much faster; truly parallel builds serialize.
  Give each *simultaneous* builder its own directory (e.g. `lognotes-target-a`, `-b`) if that
  bites, and accept the duplicate disk.
- All worktrees sharing a directory must use the same toolchain (this repo pins one in
  `rust-toolchain.toml`) and the same Qt install, or cargo rebuilds the Qt-linked crates when
  they alternate.
- `cargo clean` in one worktree empties the cache for everyone. Clean by deleting the directory
  deliberately, not as a reflex.
- The directory grows; prune it when it passes a few tens of GB.

## Option 2: sccache (parallel-safe, smaller win)

[sccache](https://github.com/mozilla/sccache) caches compiler outputs content-addressed, so
parallel worktrees do not lock each other out. It caches rustc and the C/C++ shim compiles
(cxx-qt drives them through the `cc` crate, which honours `CC`/`CXX`).

Install once (`cargo install sccache`, or your package manager / `winget install Mozilla.sccache`
on Windows), then:

Linux:

```bash
export RUSTC_WRAPPER=sccache
export CC="sccache cc" CXX="sccache c++"
sccache --show-stats   # confirm hits after a build
```

Windows (PowerShell; MSVC):

```powershell
$env:RUSTC_WRAPPER = "sccache"
$env:CC = "sccache cl"
$env:CXX = "sccache cl"
sccache --show-stats
```

Caveats:

- Incremental compilation is disabled under sccache, so the crate you are actively editing
  rebuilds in full each time. For `lognotes-qt` that can make the inner loop *slower*; sccache
  wins on dependencies and across worktrees, not on the crate under edit.
- It does not cache linking, build-script execution, or QML compilation, which are a real share
  of a `lognotes-qt` build.
- Size the cache (`SCCACHE_CACHE_SIZE=20G`) or it evicts the Qt objects you wanted kept.

## Recommendation

Shared `CARGO_TARGET_DIR` for sequential agent work (the common case here), one directory per
simultaneous builder when running bots in parallel. Reach for sccache only if lock queueing is
the measured bottleneck. CI already caches with `Swatinem/rust-cache`; nothing here changes CI.
