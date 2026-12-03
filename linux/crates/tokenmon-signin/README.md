# tokenmon-signin

The Linux web sign-in window of TokenMon. WebKitGTK needs its own GTK main
loop, which cannot share a thread with the app's Slint/winit loop, so the
browser runs in this helper process. TokenMon spawns it, speaks JSON lines on
its stdin/stdout (`linux/crates/tokenmon-signin-protocol`), and keeps every
sign-in decision itself (`tokenmon_platform::webauth`, driven by
`tokenmon-platform-linux::webauth::LinuxWebAuthHost`).

* Browser: WebKitGTK **4.1** (libsoup 3) through `wry` 0.58 and `webkit2gtk` 3.
* Private mode: every view uses an ephemeral data store (`with_incognito`), the
  helper has no devtools, no context menu, and refuses downloads. Nothing a page
  stores is written to disk; the app also points the helper's `XDG_CACHE_HOME`
  and `XDG_DATA_HOME` at a private temp dir it removes afterwards.
* The helper exits when its stdin closes, so it never outlives the app.

This crate is its own Cargo workspace with its own `Cargo.lock`: wry pulls
gtk 0.19, which cannot share a lockfile with the tray's gtk 0.18 in the root
workspace. It is listed in the root `Cargo.toml` `exclude`.

## Build dependencies

Debian / Ubuntu (22.04 or newer):

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev
```

Fedora / RHEL:

```sh
sudo dnf install gcc pkgconf-pkg-config webkit2gtk4.1-devel gtk3-devel libsoup3-devel javascriptcoregtk4.1-devel
```

## Build

```sh
cd linux/crates/tokenmon-signin
cargo build --release          # target/release/tokenmon-signin
cargo test                     # portable logic (also runs on macOS and Windows)
```

Ship the binary next to the `tokenmon` executable (it is looked up there, then
in `PATH`; `TOKENMON_SIGNIN_HELPER=/path/to/tokenmon-signin` overrides both).

## Runtime dependencies

`libwebkit2gtk-4.1-0` (Debian, Ubuntu) or `webkit2gtk4.1` (Fedora, RHEL), plus
GTK 3 and an X11 or Wayland session. TokenMon shows these package names when
the helper or WebKitGTK is missing.

## Type-checking without WebKitGTK (macOS, CI smoke)

`cargo check --target x86_64-unknown-linux-gnu` needs the `-sys` crates'
pkg-config files only to exist; with stub `.pc` files for `gtk+-3.0`, `gdk-3.0`,
`webkit2gtk-4.1`, `javascriptcoregtk-4.1`, `libsoup-3.0`, `glib-2.0`,
`gobject-2.0`, `gio-2.0`, `pango`, `cairo`, `atk` and `gdk-pixbuf-2.0` on
`PKG_CONFIG_PATH` and `PKG_CONFIG_ALLOW_CROSS=1` it type-checks the window code.
It cannot link or run it.
