# Makefile - the Linux client: build, package, test.
#
#   make -C linux package        one step: build, stage, tar.gz + SHA256SUMS (+ .deb, .rpm when the tools exist)
#   make -C linux build          cargo build --release of the tokenmon binary
#   make -C linux test           packaging tests (install.sh, glibc check) + shellcheck
#   make -C linux clippy         clippy -D warnings for the Linux crates
#   make -C linux install-local  stage the tree and install it into ~/.local
#   make -C linux help
#
# Portability: when cargo-zigbuild is installed the binary is linked against
# glibc 2.28 (GLIBC=2.28), so one tarball runs on RHEL/Rocky/Alma 8+, Ubuntu
# 20.04+ and Debian 11+. Slint's winit backend loads X11, Wayland, xkbcommon
# and fontconfig at run time, so there are few link-time dependencies and the
# zig linker is enough (no container needed). PORTABLE=0 builds with the host
# toolchain instead (fine for development, not for release). The fallback
# without zig is a build inside an almalinux:8 container; see linux/README.md.
#
# Variables: ARCH (x86_64|aarch64, default: this machine), GLIBC, PORTABLE,
# BIN (use this tokenmon binary, skip building it), SIGNIN (the tokenmon-signin
# helper for WebKitGTK 4.1; `make build-signin` on a Linux box that has
# libwebkit2gtk-4.1-dev), SIGNIN40 (the tokenmon-signin-webkit40 helper for
# WebKitGTK 4.0; `make build-signin40` where the webkit2gtk-4.0 development
# files are, ideally Rocky 8), OUT (default ../target/linux-package). Both
# helpers go in lib/tokenmon/; a missing one is a warning here and an error in
# the release workflow.
.PHONY: default help build build-signin build-signin40 package test clippy install-local clean

default: help

ROOT    := $(abspath ..)
UNAME_M := $(shell uname -m)
ARCH    ?= $(if $(filter arm64 aarch64,$(UNAME_M)),aarch64,x86_64)
GLIBC   ?= 2.28
VERSION := $(shell sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' $(ROOT)/Cargo.toml | head -n 1)
TRIPLE  := $(ARCH)-unknown-linux-gnu
HAVE_ZIGBUILD := $(shell command -v cargo-zigbuild >/dev/null 2>&1 && echo 1)
PORTABLE ?= $(if $(HAVE_ZIGBUILD),1,0)
OUT     ?= $(ROOT)/target/linux-package
HELPER_DIR := $(ROOT)/linux/crates/tokenmon-signin

ifeq ($(PORTABLE),1)
BUILT_BIN := $(ROOT)/target/$(TRIPLE)/release/tokenmon
else
BUILT_BIN := $(ROOT)/target/release/tokenmon
endif
BIN    ?= $(BUILT_BIN)
HELPER_BIN := $(HELPER_DIR)/target/release/tokenmon-signin
SIGNIN ?= $(wildcard $(HELPER_BIN))
HELPER40_BIN := $(HELPER_DIR)/webkit40/target/release/tokenmon-signin-webkit40
SIGNIN40 ?= $(wildcard $(HELPER40_BIN))

STAGE_ARGS = --version "$(VERSION)" --arch $(ARCH) --bin "$(BIN)" $(if $(SIGNIN),--signin "$(SIGNIN)",) $(if $(SIGNIN40),--signin40 "$(SIGNIN40)",)

help: ## List the targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-14s %s\n", $$1, $$2}'

build: ## cargo build --release of tokenmon (glibc 2.28 baseline when cargo-zigbuild is installed)
ifeq ($(PORTABLE),1)
	cd $(ROOT) && cargo zigbuild --release -p tokenmon-linux --target $(TRIPLE).$(GLIBC)
else
	@echo "note: PORTABLE=0 (no cargo-zigbuild): the binary links the host glibc and will not run on older distros"
	cd $(ROOT) && cargo build --release -p tokenmon-linux
endif

build-signin: ## Build the WebKitGTK sign-in helper (Linux with libwebkit2gtk-4.1-dev only)
	@if [ "$$(uname -s)" != Linux ]; then echo "build-signin: needs Linux with libwebkit2gtk-4.1-dev; skipping"; \
	elif ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then echo "build-signin: webkit2gtk-4.1 not found (linux/scripts/deps.sh helper); skipping"; \
	else cd $(HELPER_DIR) && cargo build --release; fi

build-signin40: ## Build the WebKitGTK 4.0 sign-in helper (Linux with the webkit2gtk-4.0 development files only)
	@if [ "$$(uname -s)" != Linux ]; then echo "build-signin40: needs Linux with libwebkit2gtk-4.0-dev or webkit2gtk3-devel; skipping"; \
	elif ! pkg-config --exists webkit2gtk-4.0 2>/dev/null; then echo "build-signin40: webkit2gtk-4.0 not found (linux/scripts/deps.sh helper40); skipping"; \
	else cd $(HELPER_DIR)/webkit40 && cargo build --release; fi

package: ## One step: build, stage, tar.gz + SHA256SUMS (+ .deb and .rpm when dpkg-deb / rpmbuild exist)
	@if [ "$(origin BIN)" != "command line" ] && [ "$(origin BIN)" != "environment" ]; then $(MAKE) build; fi
	@test -f "$(BIN)" || { echo "package: no tokenmon binary at $(BIN)"; exit 1; }
	@if [ -z "$(SIGNIN)" ]; then echo "package: WARNING no tokenmon-signin helper (WebKitGTK 4.1; set SIGNIN=..., or run 'make build-signin' on Linux): web sign-in will not work on Ubuntu 24.04 or Fedora"; fi
	@if [ -z "$(SIGNIN40)" ]; then echo "package: WARNING no tokenmon-signin-webkit40 helper (WebKitGTK 4.0; set SIGNIN40=..., or run 'make build-signin40' on Linux, ideally in rockylinux:8): web sign-in will not work on RHEL, Rocky or Alma 8 and 9"; fi
	@mkdir -p "$(OUT)"
	sh packaging/stage-tree.sh $(STAGE_ARGS) --out "$(OUT)"
	sh packaging/stage-tree.sh $(STAGE_ARGS) --out "$(OUT)/pkgtree" --no-tar >/dev/null
	@sh packaging/build-deb.sh "$(OUT)/pkgtree/tokenmon-linux-$(VERSION)-$(ARCH)" "$(OUT)" || [ $$? -eq 3 ]
	@sh packaging/build-rpm.sh "$(OUT)/pkgtree/tokenmon-linux-$(VERSION)-$(ARCH)" "$(OUT)" || [ $$? -eq 3 ]
	@rm -rf "$(OUT)/pkgtree" "$(OUT)/tokenmon-linux-$(VERSION)-$(ARCH)"
	@cd "$(OUT)" && rm -f SHA256SUMS && \
	  for f in tokenmon-linux-$(VERSION)-$(ARCH).tar.gz tokenmon_$(VERSION)_*.deb tokenmon-$(VERSION)-1.*.rpm; do \
	    [ -f "$$f" ] || continue; \
	    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$$f"; else shasum -a 256 "$$f"; fi; \
	  done > SHA256SUMS
	@echo "--- $(OUT)"; ls -l "$(OUT)" | sed 1d; cat "$(OUT)/SHA256SUMS"

test: ## Packaging tests (install.sh, glibc check) and shellcheck when installed
	sh packaging/tests/test_install.sh
	sh packaging/tests/test_glibc_check.sh
	@if command -v shellcheck >/dev/null 2>&1; then \
	  shellcheck -s sh packaging/install.sh packaging/stage-tree.sh packaging/build-deb.sh packaging/build-rpm.sh \
	    packaging/tests/*.sh scripts/check-glibc.sh && shellcheck scripts/deps.sh && echo "shellcheck clean"; \
	else echo "shellcheck not installed; skipped"; fi

clippy: ## cargo clippy -D warnings for the Linux crates
	cd $(ROOT) && cargo clippy -p tokenmon-platform-linux -p tokenmon-linux --all-targets -- -D warnings

install-local: ## Stage the tree from a fresh build and install it into ~/.local (no dependency check)
	@test -f "$(BIN)" || $(MAKE) build
	sh packaging/stage-tree.sh $(STAGE_ARGS) --out "$(OUT)/local" --no-tar
	sh "$(OUT)/local/tokenmon-linux-$(VERSION)-$(ARCH)/install.sh" --no-deps --force

clean: ## Remove the packaging output
	@test -n "$(OUT)" && rm -rf "$(OUT)"
