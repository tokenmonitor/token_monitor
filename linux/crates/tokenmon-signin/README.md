# tokenmon-signin

The Linux web sign-in window of TokenMon. WebKitGTK needs its own GTK main
loop, which cannot share a thread with the app's Slint/winit loop, so the
browser runs in this helper process. TokenMon spawns it, speaks JSON lines on
its stdin/stdout (`linux/crates/tokenmon-signin-protocol`), and keeps every
sign-in decision itself (`tokenmon_platform::webauth`, driven by
`tokenmon-platform-linux::webauth::LinuxWebAuthHost`).

* Two helpers, one window. WebKitGTK 4.1 (libsoup 3) and 4.0 (libsoup 2) cannot
  be linked into one program, and the Rust bindings for them (gtk 0.19 and gtk
  0.15) cannot share a Cargo resolution, so there are two packages that share
  the window code (`src/ui.rs`, included by `#[path]`) and the portable logic
  (this library):
  * `tokenmon-signin` (this directory): WebKitGTK **4.1** through `wry` 0.58 and
    `webkit2gtk` 3. Ubuntu 24.04+, Debian 13, Fedora 38+, RHEL 10.
  * `tokenmon-signin-webkit40` (`webkit40/`, its own workspace and lockfile):
    WebKitGTK **4.0** straight on `webkit2gtk` 0.18 and gtk 0.15, no `wry`.
    RHEL, Rocky and Alma 8 and 9, Ubuntu 20.04 and 22.04, Debian 11 and 12.
  Each package supplies two small modules the window code uses: `engine` (build
  the ephemeral view, the popup hook, the URL of a policy decision, cookies) and
  `compat` (the gtk version differences in signal return values). TokenMon tries
  the 4.1 helper first and starts the 4.0 one when WebKitGTK 4.1 is missing.
  WebKitGTK 4.0 cannot list all cookies before 2.42, so that helper reads the
  cookies of every place the window visited (`src/visited.rs`).
* Private mode: every view uses an ephemeral data store (`with_incognito`, or
  `WebContext::new_ephemeral()` in the 4.0 helper), the helper has no devtools, no context menu, and refuses downloads. Nothing a page
  stores is written to disk; the app also points the helper's `XDG_CACHE_HOME`
  and `XDG_DATA_HOME` at a private temp dir it removes afterwards.
* The helper exits when its stdin closes, so it never outlives the app.

Both packages are their own Cargo workspaces with their own `Cargo.lock`: wry
pulls gtk 0.19, which cannot share a lockfile with the tray's gtk 0.18 in the
root workspace (the directory is in the root `Cargo.toml` `exclude`), and gtk
0.15 cannot share one with gtk 0.19. The 4.1 package has a default feature
`webkit41` (the GTK dependencies); the 4.0 package depends on this library with
`default-features = false`, so no GTK 0.19 crate enters its lockfile. Portable
tests: `cargo test --no-default-features` here (needs no WebKitGTK at all).

## Build dependencies

Debian / Ubuntu (22.04 or newer):

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev
```

Fedora / RHEL 10:

```sh
sudo dnf install gcc pkgconf-pkg-config webkit2gtk4.1-devel gtk3-devel libsoup3-devel javascriptcoregtk4.1-devel
```

The 4.0 helper (`webkit40/`), RHEL / Rocky / Alma 8 and 9 (glibc 2.28 on 8, so
build it there for the oldest baseline):

```sh
sudo dnf install gcc pkgconf-pkg-config webkit2gtk3-devel gtk3-devel libsoup-devel
# Ubuntu 22.04 / Debian 12: libwebkit2gtk-4.0-dev libgtk-3-dev libsoup2.4-dev
```

## Build

```sh
cd linux/crates/tokenmon-signin
cargo build --release          # target/release/tokenmon-signin
cargo test                     # portable logic (also runs on macOS and Windows)
(cd webkit40 && cargo build --release)   # webkit40/target/release/tokenmon-signin-webkit40
```

Ship both binaries in `lib/tokenmon/` next to the install prefix's `bin/`. The
app looks for them next to its executable, in `../lib/tokenmon`, then in `PATH`
(`TOKENMON_SIGNIN_HELPER=/path/to/helper` overrides all of that and is then the
only candidate). Run either with `--version` to check that its libraries load.

## Runtime dependencies

One of: `libwebkit2gtk-4.1-0` (Debian, Ubuntu 24.04+), `webkit2gtk4.1` (Fedora,
RHEL 10), `libwebkit2gtk-4.0-37` (Debian 11/12, Ubuntu 20.04/22.04) or
`webkit2gtk3` (RHEL, Rocky, Alma 8 and 9), plus GTK 3 and an X11 or Wayland
session. TokenMon shows these package names when no helper can start.

## Type-checking without WebKitGTK (macOS, CI smoke)

`cargo check --target x86_64-unknown-linux-gnu` needs the `-sys` crates'
pkg-config files only to exist; with stub `.pc` files for `gtk+-3.0`, `gdk-3.0`,
`webkit2gtk-4.1`, `javascriptcoregtk-4.1`, `libsoup-3.0` (4.0 helper:
`webkit2gtk-4.0`, `javascriptcoregtk-4.0`, `libsoup-2.4` at version 2.62 or newer), `glib-2.0`,
`gobject-2.0`, `gio-2.0`, `pango`, `cairo`, `atk` and `gdk-pixbuf-2.0` on
`PKG_CONFIG_PATH` and `PKG_CONFIG_ALLOW_CROSS=1` it type-checks the window code.
It cannot link or run it.
