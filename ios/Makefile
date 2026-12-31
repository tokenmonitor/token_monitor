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
CATALOG  := Generated/Assets.xcassets
LOGOS    := $(ROOT)/common/crates/tokenmon-ui/ui/assets/logos
# The Mac app draws its icon source stretched to a square.
ART      := $(ROOT)/macos/scripts/app-icon-source.png
INFO     := "info":{"author":"xcode","version":1}

.PHONY: help rust bindings assets project build install launch run clean

help: ## Show this help (default)
	@awk 'BEGIN { FS = ":.*## " } /^[a-zA-Z_-]+:.*## / { printf "  %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

rust: ## Build the Rust library for iPhone
	IPHONEOS_DEPLOYMENT_TARGET=$(MIN_IOS) $(CARGO) build --locked -j $(JOBS) -p tokenmon-ios --release --target $(TARGET)

bindings: rust ## Generate the Swift bindings from the library
	$(CARGO) run --locked -j $(JOBS) -q -p tokenmon-ios --features bindgen --bin uniffi-bindgen -- \
		generate $(LIBRARY) --language swift --out-dir Generated

assets: ## Make the asset catalog from the desktop apps' art
	rm -rf $(CATALOG)
	mkdir -p $(CATALOG)/AppIcon.appiconset $(CATALOG)/claude.imageset $(CATALOG)/chatgpt.imageset $(CATALOG)/grok.imageset $(CATALOG)/openrouter.imageset $(CATALOG)/LaunchBackground.colorset
	printf '%s\n' '{$(INFO)}' > $(CATALOG)/Contents.json
	sips -z 1024 1024 $(ART) --out $(CATALOG)/AppIcon.appiconset/icon.png >/dev/null
	printf '%s\n' '{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],$(INFO)}' > $(CATALOG)/AppIcon.appiconset/Contents.json
	python3 -I scripts/mascot.py $(LOGOS)/tokenmon-mark.svg $(CATALOG)/Mascot.imageset 220
	python3 -I scripts/mascot.py $(LOGOS)/tokenmon-mark.svg $(CATALOG)/MascotResting.imageset 220 asleep
	# Drawn at its size, so the outline keeps its width.
	python3 -I scripts/mascot.py $(LOGOS)/tokenmon-mark.svg $(CATALOG)/MascotSmall.imageset 40
	# The line above the clock draws an image at its own size.
	for pair in claude:anthropic chatgpt:openai grok:grok; do set=$(CATALOG)/$${pair%:*}Inline.imageset; mkdir -p $$set; sed -E '1s/ width="[0-9]+" height="[0-9]+"/ width="16" height="16"/' $(LOGOS)/$${pair#*:}.svg > $$set/logo.svg; printf '%s\n' '{"images":[{"filename":"logo.svg","idiom":"universal"}],$(INFO),"properties":{"preserves-vector-representation":true,"template-rendering-intent":"template"}}' > $$set/Contents.json; done
	cp $(LOGOS)/anthropic.svg $(CATALOG)/claude.imageset/logo.svg
	cp $(LOGOS)/openai.svg $(CATALOG)/chatgpt.imageset/logo.svg
	cp $(LOGOS)/grok.svg $(CATALOG)/grok.imageset/logo.svg
	cp $(LOGOS)/openrouter.svg $(CATALOG)/openrouter.imageset/logo.svg
	printf '%s\n' '{"colors":[{"idiom":"universal","color":{"color-space":"srgb","components":{"red":"0x1E","green":"0x1E","blue":"0x1E","alpha":"1.000"}}}],$(INFO)}' > $(CATALOG)/LaunchBackground.colorset/Contents.json
	for set in claude chatgpt grok openrouter; do printf '%s\n' '{"images":[{"filename":"logo.svg","idiom":"universal"}],$(INFO),"properties":{"preserves-vector-representation":true,"template-rendering-intent":"template"}}' > $(CATALOG)/$$set.imageset/Contents.json; done

project: bindings assets ## Generate the Xcode project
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
