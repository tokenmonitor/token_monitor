# Makefile - TokenMon for macOS (Rust). Builds TokenMon.app with the Swift app's
# bundle identifier, so it replaces the Swift app in ../swift in place.
.PHONY: default help build run run-mock stop test pkg zip dist clean _pkg _zip

default: help

ROOT       := $(abspath $(CURDIR)/../..)
APP_NAME   := TokenMon
BUNDLE_ID  := com.modelmonitor.app
OUT_DIR    := $(ROOT)/target/macos
APP        := $(OUT_DIR)/$(APP_NAME).app
VERSION    ?= $(shell sed -n 's/^version *= *"\([^"]*\)".*/\1/p' $(ROOT)/Cargo.toml | head -1)
VERSION    := $(if $(VERSION),$(VERSION),0.0.0)
PKG        := $(OUT_DIR)/TokenMon-$(VERSION).pkg
ZIP        := $(OUT_DIR)/TokenMon-$(VERSION).zip
LOG        := /tmp/tokenmon-macos.log
# The pkg is signed with the first "Developer ID Installer" identity in the
# keychain, or DEVELOPER_ID_INSTALLER when set (unsigned otherwise).
DEVELOPER_ID_INSTALLER ?= $(shell security find-identity -v 2>/dev/null | sed -n 's/.*"\(Developer ID Installer:[^"]*\)".*/\1/p' | head -1)

help: ## List targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-9s %s\n", $$1, $$2}'

build: ## Build and sign TokenMon.app into target/macos (Developer ID when available, else ad hoc)
	@$(CURDIR)/scripts/bundle.sh

test: ## Run the macOS crate tests
	@cd $(ROOT) && cargo test -p tokenmon-macos

run: build ## Build and launch with your real providers (an ad-hoc build asks once for Keychain access)
	@pkill -f "$(OUT_DIR)" 2>/dev/null || true
	@"$(APP)/Contents/MacOS/tokenmon-macos" >$(LOG) 2>&1 &
	@printf "TokenMon running in the menu bar (log: $(LOG)). Stop it with: make -C macos/rust stop\n"

run-mock: build ## Build and launch against a local mock OpenRouter (no credentials, no Keychain)
	@pkill -f "$(OUT_DIR)" 2>/dev/null || true
	@"$(APP)/Contents/MacOS/tokenmon-macos" --mock-openrouter >$(LOG) 2>&1 &
	@printf "TokenMon (mock data) running in the menu bar (log: $(LOG)).\n"

stop: ## Quit the app started by run or run-mock
	@pkill -f "$(OUT_DIR)" 2>/dev/null || true

pkg: build _pkg ## Build the installer .pkg

zip: build _zip ## Build the app zip the in-app updater installs

dist: build _pkg _zip ## Build the .pkg and the .zip

# Internal: package the already-built (and, in CI, notarized) app.
_pkg:
	@rm -rf "$(OUT_DIR)/pkgroot" && mkdir -p "$(OUT_DIR)/pkgroot/Applications"
	@ditto "$(APP)" "$(OUT_DIR)/pkgroot/Applications/$(APP_NAME).app"
	@pkgbuild --analyze --root "$(OUT_DIR)/pkgroot" "$(OUT_DIR)/component.plist" >/dev/null
	@plutil -replace 0.BundleIsRelocatable -bool NO "$(OUT_DIR)/component.plist"
	@if [ -n "$(DEVELOPER_ID_INSTALLER)" ]; then \
		pkgbuild --root "$(OUT_DIR)/pkgroot" --component-plist "$(OUT_DIR)/component.plist" \
			--identifier "$(BUNDLE_ID)" --version "$(VERSION)" --install-location "/" \
			--sign "$(DEVELOPER_ID_INSTALLER)" --timestamp "$(PKG)"; \
	else \
		pkgbuild --root "$(OUT_DIR)/pkgroot" --component-plist "$(OUT_DIR)/component.plist" \
			--identifier "$(BUNDLE_ID)" --version "$(VERSION)" --install-location "/" "$(PKG)"; \
		echo "Package is unsigned (no Developer ID Installer identity)."; \
	fi
	@rm -rf "$(OUT_DIR)/pkgroot" "$(OUT_DIR)/component.plist"
	@echo "Package: $(PKG)"

_zip:
	@rm -f "$(ZIP)"
	@ditto -c -k --norsrc --noextattr --noacl --keepParent "$(APP)" "$(ZIP)"
	@echo "Zip: $(ZIP)"

clean: ## Remove target/macos
	@rm -rf "$(OUT_DIR)"
