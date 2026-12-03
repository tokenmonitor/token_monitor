# Makefile - repository-wide release tasks. The per-app Makefiles are in
# macos/, windows/, linux/ and common/ (run them as `make -C <folder> <target>`).
#
#   make release VERSION=1.15.0   # bump, tag, build every installer, publish, verify the website
#   make release                  # release the version already in the tree
#
# Each task wraps common/scripts/release/release.py (tested; see
# skills/tokenmon-release/SKILL.md). Needs git and an authenticated gh.
.PHONY: default help release release-bump release-preflight release-tag release-wait release-publish release-verify installers

default: help

RELEASE := python3 -I common/scripts/release/release.py
VERSION_ARG = $(if $(VERSION),--version $(VERSION),)

help: ## List the targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-18s %s\n", $$1, $$2}'

release: ## One step: bump (when VERSION is new), tag v+windows-v+linux-v, build, publish, verify the website
	@$(RELEASE) all $(VERSION_ARG)

release-bump: ## Only bump every version file to VERSION, gate, commit, push, wait for CI
	@test -n "$(VERSION)" || { echo "usage: make release-bump VERSION=X.Y.Z"; exit 1; }
	@$(RELEASE) bump --version $(VERSION)

release-preflight: ## Check master is clean, synced, versions match, tags free, CI green
	@$(RELEASE) preflight $(VERSION_ARG)

release-tag: ## Push v, windows-v and linux-v <version> (starts the CI builds)
	@$(RELEASE) tag

release-wait: ## Wait for the Release, Windows release and Linux release workflows
	@$(RELEASE) wait

release-publish: ## Publish the Windows and Linux drafts (not "latest") and mark the v release latest
	@$(RELEASE) publish

release-verify: ## Check every release file, then run the website's live download check
	@$(RELEASE) verify

installers: ## Dry run: build the macOS pkg and Windows MSI in CI, publish nothing (Linux: make -C linux package)
	@gh workflow run build-installers.yml --ref master
	@echo "Started. Watch: gh run list -R tokenmonitor/token_monitor --workflow build-installers.yml --limit 1"
