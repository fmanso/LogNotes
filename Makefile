# The everyday commands, with the two things that make them slow out of the way.
#
# 1. On Linux every recipe runs in its own cgroup slice with a memory cap (Windows has neither
#    systemd-run nor cgroups, so there the cargo commands run directly). A cargo build inside the desktop's own
#    scope is what once got the whole session killed by systemd-oomd; isolated, the build can be the one
#    that dies instead.
# 2. Plenty of parallelism is then safe: the cap, not a low job count, is what protects the machine.

# On Windows the recipes run under cmd.exe: no systemd-run scope and no bash, so the same cargo
# commands run directly. `export` puts CARGO_BUILD_JOBS in every recipe's environment on both
# platforms; a `VAR=value command` prefix is POSIX-shell syntax that cmd.exe rejects.
ifeq ($(OS),Windows_NT)
SLICE =
PY = python
# A terminal opened before cargo/Qt were added to the user PATH keeps the old environment: cmd.exe
# never reloads it, so `cargo` is simply not found there. Prepend cargo (and Qt, when found) to
# PATH in each recipe instead of trusting the shell's PATH; a missing QTDIR falls back to a
# ~/Qt/6.*/msvc2022_64 install when one exists there.
CARGO_BIN = $(if $(CARGO_HOME),$(CARGO_HOME),$(USERPROFILE)/.cargo)/bin
ifeq ($(QTDIR),)
QTDIR = $(firstword $(wildcard $(USERPROFILE)/Qt/6.*/msvc2022_64))
ifneq ($(QTDIR),)
export QTDIR
endif
endif
ifeq ($(QTDIR),)
PATH_PREFIX = set "PATH=$(CARGO_BIN);%PATH%" &&
else
PATH_PREFIX = set "PATH=$(CARGO_BIN);$(QTDIR)\bin;%PATH%" &&
endif
else
SLICE = systemd-run --user --scope --slice=lognotes-build.slice -p MemoryHigh=6G -p MemoryMax=10G --
PY = python3
PATH_PREFIX =
endif
export CARGO_BUILD_JOBS = 6
# A Wayland compositor does not activate the harness's unmanaged test window, so Qt never delivers
# its window shortcuts. When XWayland is present (a Wayland session with DISPLAY set), the xcb
# plugin does activate it: drive the visible harness through xcb by default. Override the choice
# with `make livetest LIVETEST_PLATFORM=wayland` (or `LIVETEST_PLATFORM=` to leave Qt's default).
# The software Quick backend and basic render loop match the scheduled GUI workflow.
ifneq ($(OS),Windows_NT)
LIVETEST_PLATFORM ?= $(if $(filter wayland,$(XDG_SESSION_TYPE)),$(if $(DISPLAY),xcb))
endif
LIVETEST_PLATFORM_ENV = $(if $(LIVETEST_PLATFORM),QT_QPA_PLATFORM=$(LIVETEST_PLATFORM))
LIVETEST = $(LIVETEST_PLATFORM_ENV) QSG_RENDER_LOOP=basic QT_QUICK_BACKEND=software cargo run -p lognotes-qt --features driver -- --livetest
LIVETEST_NAVIGATION = $(LIVETEST_PLATFORM_ENV) QSG_RENDER_LOOP=basic QT_QUICK_BACKEND=software cargo run -p lognotes-qt --features driver -- --livetest-navigation
QML_DIAGNOSTICS = QT_QPA_PLATFORM=offscreen QSG_RENDER_LOOP=basic cargo run -p lognotes-qt --features driver --
# The full and navigation QML diagnostics drive the same scenarios as the visible harness: they type
# and use window shortcuts, so they need an active window rather than the offscreen plugin that can
# drop key events. They take the same platform as `livetest` (xcb under Wayland's XWayland), and CI
# runs them under Xvfb with QT_QPA_PLATFORM=xcb in the environment.
QML_DIAGNOSTICS_SCENARIO = $(LIVETEST_PLATFORM_ENV) QSG_RENDER_LOOP=basic QT_QUICK_BACKEND=software cargo run -p lognotes-qt --features driver --

# Recursive, not `:=`: only `dist` needs them, and evaluating up front would run sed/uname on
# every Windows invocation of every other target.
VERSION = $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH = $(shell uname -m)

.PHONY: build release test lint check-fast test-fast lint-fast hooks livetest qml-diagnostics qml-diagnostics-full qml-diagnostics-navigation run dist web

## Build the app (debug).
build:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo build -p lognotes-qt
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo build -p lognotes-qt'
endif

## Build the app (release).
release:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo build -p lognotes-qt -p lognotes-mcp --release
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo build -p lognotes-qt -p lognotes-mcp --release'
endif

## Every unit test, core and bridge.
test:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo test --workspace
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo test --workspace'
endif

## Formatting, then clippy over every target with the rules of [workspace.lints]; the driver feature adds the window harness.
lint:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo fmt --all --check && cargo clippy --workspace --all-targets && cargo clippy --workspace --all-targets --features lognotes-qt/driver
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo fmt --all --check && cargo clippy --workspace --all-targets && cargo clippy --workspace --all-targets --features lognotes-qt/driver'
endif

# Tiered gates (see AGENTS.md): the inner loop checks only the crate being touched, so an agent
# iterating on core never pays for Qt. CRATE defaults to lognotes-core; TEST is an optional
# test-name filter for test-fast.
CRATE ?= lognotes-core
TEST ?=

## Inner loop: type-check one crate. make check-fast CRATE=lognotes-qt
check-fast:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo check -p $(CRATE)
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo check -p $(CRATE)'
endif

## Inner loop: run one crate's tests, optionally filtered. make test-fast CRATE=lognotes-core TEST=agenda
test-fast:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo test -p $(CRATE) $(TEST)
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo test -p $(CRATE) $(TEST)'
endif

## Inner loop: formatting plus clippy on one crate. The driver clippy pass belongs to lint, and
## only matters when Qt or the driver changed.
lint-fast:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) cargo fmt --all --check && cargo clippy -p $(CRATE) --all-targets
else
	$(SLICE) bash -c 'cd $(CURDIR) && cargo fmt --all --check && cargo clippy -p $(CRATE) --all-targets'
endif

## Run the tracked pre-commit hook in this clone; once per clone.
hooks:
	git config core.hooksPath .githooks

## The whole window, driven: typing, links, search, themes. Screenshots land in $TMPDIR/lognotes-livetest.
livetest:
ifeq ($(OS),Windows_NT)
	set "QSG_RENDER_LOOP=basic" && $(PATH_PREFIX) cargo run -p lognotes-qt --features driver -- --livetest && cargo run -p lognotes-qt --features driver -- --livetest-navigation
else
	$(SLICE) bash -c 'cd $(CURDIR) && $(LIVETEST) && $(LIVETEST_NAVIGATION)'
endif

## Boot the main window offscreen and fail if it prints a QML diagnostic. This is the PR gate: the
## deterministic startup-and-hover path, with no keyboard input, so an offscreen window that misses
## activation cannot fail it; the harness's last check does the matching.
qml-diagnostics:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) powershell -NoProfile -ExecutionPolicy Bypass -File scripts/qml-diagnostics.ps1 -Mode "--livetest-diagnostics" -CargoBin "$(CARGO_BIN)" -QtDir "$(QTDIR)"
else
	$(SLICE) bash -c 'cd $(CURDIR) && tmp=$$(mktemp -d) && trap "rm -rf $$tmp" EXIT && export TMPDIR=$$tmp && $(QML_DIAGNOSTICS) --livetest-diagnostics'
endif

## The full main scenario's diagnostics check. It runs under Xvfb with xcb on pushes to main and other
## full-CI runs, and in the scheduled GUI workflow, not on every pull request, so the PR gate stays
## free of keyboard typing.
qml-diagnostics-full:
ifeq ($(OS),Windows_NT)
	@echo qml-diagnostics-full is POSIX-only: the full scenario needs an active window and the platform font database, which the Windows offscreen plugin does not provide; run make livetest (visible window) on Windows. & exit /b 1
else
	$(SLICE) bash -c 'cd $(CURDIR) && tmp=$$(mktemp -d) && trap "rm -rf $$tmp" EXIT && export TMPDIR=$$tmp && $(QML_DIAGNOSTICS_SCENARIO) --livetest'
endif

## The navigation scenario's diagnostics check. It runs under Xvfb with xcb on pushes to main and other
## full-CI runs, and in the scheduled GUI workflow, not on every pull request, so the PR gate stays
## cheap without losing coverage.
qml-diagnostics-navigation:
ifeq ($(OS),Windows_NT)
	$(PATH_PREFIX) powershell -NoProfile -ExecutionPolicy Bypass -File scripts/qml-diagnostics.ps1 -Mode "--livetest-navigation" -CargoBin "$(CARGO_BIN)" -QtDir "$(QTDIR)"
else
	$(SLICE) bash -c 'cd $(CURDIR) && tmp=$$(mktemp -d) && trap "rm -rf $$tmp" EXIT && export TMPDIR=$$tmp && $(QML_DIAGNOSTICS_SCENARIO) --livetest-navigation'
endif

## Build the local Excalidraw canvas bundle (Node 20+ and npm once; the packaged app needs neither).
web:
	cd lognotes-qt/web && npm install && npm run build

## Run the app itself (needs a display; not isolated, because it is the thing you are looking at).
run:
	$(PATH_PREFIX) cargo run -p lognotes-qt

## Package the Linux build: the binary, a desktop entry, an icon, the readme and the licence.
ifeq ($(OS),Windows_NT)
dist:
	@echo make dist is the Linux package. On Windows run make release, then powershell -File packaging/windows.ps1.
else
dist: release
	rm -rf dist/stage
	mkdir -p dist/stage/lognotes-$(VERSION)
	cp target/release/lognotes-qt dist/stage/lognotes-$(VERSION)/
	cp target/release/lognotes-mcp dist/stage/lognotes-$(VERSION)/
	cp packaging/lognotes.desktop packaging/lognotes.svg README.md LICENSE dist/stage/lognotes-$(VERSION)/
	cp -r lognotes-qt/web/dist dist/stage/lognotes-$(VERSION)/web
	tar -czf dist/lognotes-$(VERSION)-linux-$(ARCH).tar.gz -C dist/stage lognotes-$(VERSION)
	@echo dist/lognotes-$(VERSION)-linux-$(ARCH).tar.gz
endif
