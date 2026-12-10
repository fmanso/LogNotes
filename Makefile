# The everyday commands, with the two things that make them slow out of the way.
#
# 1. Every recipe runs in its own cgroup slice with a memory cap. A cargo build inside the desktop's own
#    scope is what once got the whole session killed by systemd-oomd; isolated, the build can be the one
#    that dies instead.
# 2. Plenty of parallelism is then safe: the cap, not a low job count, is what protects the machine.

SLICE = systemd-run --user --scope --slice=lognotes-build.slice -p MemoryHigh=6G -p MemoryMax=10G --
JOBS = CARGO_BUILD_JOBS=6
LIVETEST = QSG_RENDER_LOOP=basic $(JOBS) cargo run -p lognotes-qt --features driver -- --livetest

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH := $(shell uname -m)

.PHONY: build release test lint hooks livetest run dist web spec-coverage

## Build the app (debug).
build:
	$(SLICE) bash -c 'cd $(CURDIR) && $(JOBS) cargo build -p lognotes-qt'

## Build the app (release).
release:
	$(SLICE) bash -c 'cd $(CURDIR) && $(JOBS) cargo build -p lognotes-qt -p lognotes-mcp --release'

## Every unit test, core and bridge.
test:
	$(SLICE) bash -c 'cd $(CURDIR) && $(JOBS) cargo test --workspace'

## Formatting, then clippy over every target with the rules of [workspace.lints]; the driver feature adds the window harness.
## The spec check runs first: it is the one that says whether the tests still answer the contract.
lint: spec-coverage
	$(SLICE) bash -c 'cd $(CURDIR) && cargo fmt --all --check && $(JOBS) cargo clippy --workspace --all-targets && $(JOBS) cargo clippy --workspace --all-targets --features lognotes-qt/driver'

## Every scenario in openspec/specs is cited by a test or listed in the shrinking baseline.
spec-coverage:
	python3 scripts/spec-coverage.py

## Run the tracked pre-commit hook in this clone; once per clone.
hooks:
	git config core.hooksPath .githooks

## The whole window, driven: typing, links, search, themes. Screenshots land in $TMPDIR/lognotes-livetest.
livetest:
	$(SLICE) bash -c 'cd $(CURDIR) && $(LIVETEST)'

## Build the local Excalidraw canvas bundle (Node 20+ and npm once; the packaged app needs neither).
web:
	cd lognotes-qt/web && npm install && npm run build

## Run the app itself (needs a display; not isolated, because it is the thing you are looking at).
run:
	$(JOBS) cargo run -p lognotes-qt

## Package the Linux build: the binary, a desktop entry, an icon, the readme and the licence.
dist: release
	rm -rf dist/stage
	mkdir -p dist/stage/lognotes-$(VERSION)
	cp target/release/lognotes-qt dist/stage/lognotes-$(VERSION)/
	cp target/release/lognotes-mcp dist/stage/lognotes-$(VERSION)/
	cp packaging/lognotes.desktop packaging/lognotes.svg README.md LICENSE dist/stage/lognotes-$(VERSION)/
	cp -r lognotes-qt/web/dist dist/stage/lognotes-$(VERSION)/web
	tar -czf dist/lognotes-$(VERSION)-linux-$(ARCH).tar.gz -C dist/stage lognotes-$(VERSION)
	@echo dist/lognotes-$(VERSION)-linux-$(ARCH).tar.gz
