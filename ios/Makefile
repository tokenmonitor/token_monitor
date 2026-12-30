# Makefile - TokenMon for iPhone. Builds the Rust library, generates the Swift
# bindings and the Xcode project, then builds, installs and launches the app.
# Signing needs ios/Local.xcconfig (not committed) with one line:
#   DEVELOPMENT_TEAM = <your Apple team id>

.DEFAULT_GOAL := help
SHELL   := /bin/sh
.SHELLFLAGS := -ec

CARGO    ?= cargo
JOBS     ?= 6
TARGET   := aarch64-apple-ios
MIN_IOS  := 17.0
ROOT     := ..
LIBRARY  := $(ROOT)/target/$(TARGET)/release/libtokenmon_ios.a
APP_ID   := com.modelmonitor.app.ios
APP      := build/Build/Products/Release-iphoneos/TokenMon.app
ICONSET  := Generated/Assets.xcassets/AppIcon.appiconset

.PHONY: help rust bindings icon project build install launch run clean

help: ## Show this help (default)
	@awk 'BEGIN { FS = ":.*## " } /^[a-zA-Z_-]+:.*## / { printf "  %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

rust: ## Build the Rust library for iPhone
	IPHONEOS_DEPLOYMENT_TARGET=$(MIN_IOS) $(CARGO) build --locked -j $(JOBS) -p tokenmon-ios --release --target $(TARGET)

bindings: rust ## Generate the Swift bindings from the library
	$(CARGO) run --locked -j $(JOBS) -q -p tokenmon-ios --features bindgen --bin uniffi-bindgen -- \
		generate $(LIBRARY) --language swift --out-dir Generated

# The Mac app draws the same source stretched to a square.
icon: ## Make the app icon from the Mac app's icon source
	mkdir -p $(ICONSET)
	sips -z 1024 1024 $(ROOT)/macos/scripts/app-icon-source.png --out $(ICONSET)/icon.png >/dev/null
	printf '%s\n' '{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}' > $(ICONSET)/Contents.json
	printf '%s\n' '{"info":{"author":"xcode","version":1}}' > Generated/Assets.xcassets/Contents.json

project: bindings icon ## Generate the Xcode project
	@test -f Local.xcconfig || { echo "ios/Local.xcconfig is missing (see the top of this Makefile)" >&2; exit 1; }
	xcodegen generate --quiet

build: project ## Build and sign the app for a device
	xcodebuild -quiet -project TokenMon.xcodeproj -scheme TokenMon -configuration Release \
		-destination 'generic/platform=iOS' -derivedDataPath build -jobs $(JOBS) \
		-allowProvisioningUpdates build

install: build ## Install on the device: make install DEVICE=<id>
	@test -n "$(DEVICE)" || { echo "give DEVICE=<id> (xcrun devicectl list devices)" >&2; exit 1; }
	xcrun devicectl device install app --device $(DEVICE) $(APP)

launch: ## Launch the installed app: make launch DEVICE=<id>
	xcrun devicectl device process launch --terminate-existing --device $(DEVICE) $(APP_ID)

run: install launch ## Build, install and launch

clean: ## Remove the Xcode build output and generated files
	rm -rf build Generated TokenMon.xcodeproj
