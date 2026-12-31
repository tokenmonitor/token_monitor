# TokenMon for iPhone

Claude, ChatGPT and Grok limits and daily budgets and OpenRouter credits on an
iPhone. Its small widgets show one plan, a plan's two limits, the next reset,
or the mascot saying whether to keep going. Its medium widgets show up to four
providers, or one plan's week by day, and its large ones show every provider
and the next reset, one plan in full, or today's use by hour. A widget for one
plan starts on the first plan in use, in the app's order; touch and hold it to
choose another. On the Lock Screen it shows one plan as a ring or as a line
above the clock, or a plan's limits as bars. It can notify when a plan or a key
limit passes a chosen share; that is checked when the app refreshes. Each
provider has a switch in Settings: one that is off is not shown or fetched and
stays signed in. It is dark unless Light mode is on in Settings, and the Home
Screen widgets follow. It is a test build installed from Xcode. It is not on
TestFlight or the App Store.

## Layout

| Path | What it holds |
|---|---|
| `crates/tokenmon-ios/` | The Rust bridge over the shared crates: sign-in rules, requests, parsing, sessions and the widget's snapshot |
| `App/` | The SwiftUI app: screens, the web view sign-in, the Keychain and background refresh |
| `Widgets/` | The widget extension. It reads the snapshot and makes no request |
| `Shared/` | What the app and the widget both draw with and read |
| `project.yml` | XcodeGen input. The Xcode project and the Swift bindings are generated |

## Build and install

You need a Mac with Xcode, XcodeGen, the Rust toolchain of this repository with
the `aarch64-apple-ios` target, an Apple development certificate and an iPhone
in Developer Mode.

Create `ios/Local.xcconfig` (not committed) with your Apple team id:

```
DEVELOPMENT_TEAM = <team id>
```

Then:

```sh
xcrun devicectl list devices
make -C ios run DEVICE=<id>
```

The app and the widget share the App Group `group.com.modelmonitor.app.ios`.
Xcode's automatic signing registers it and the two app ids on the first build.

## Data

* Sessions and the OpenRouter API key are one Keychain item, on this device
  only, readable after the first unlock and never synced. The widget cannot
  read it.
* The App Group holds a snapshot of usage figures, with no cookie, token or
  e-mail.
* Only the app talks to the providers, so cookies that change are renewed in
  one place.

## Tests

`cargo test -p tokenmon-ios` runs the bridge on the host with an in-memory
Keychain and canned usage. `make -C common test` includes it.
