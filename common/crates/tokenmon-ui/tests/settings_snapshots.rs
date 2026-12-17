//! Offscreen renders of each Settings tab with the Slint software renderer.
//!
//! Slint allows one platform per process and UI objects are single-threaded, so
//! all four tabs render inside one test. Images are written as PPM files under
//! the cargo target tmp dir for eyeballing; the assertions check that each tab
//! drew real content and that tabs differ.
#![allow(missing_docs)]

mod common;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType,
};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize};
use tokenmon_core::ProviderId;
use tokenmon_ui::settings::bind::create_settings_window;
use tokenmon_ui::settings::{AccountStatus, HostStatus, SettingsViewModel};

const WIDTH: u32 = 480;
const HEIGHT: u32 = 640;

struct TestPlatform {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

fn render(window: &MinimalSoftwareWindow) -> Vec<PremultipliedRgbaColor> {
    let mut buf = vec![PremultipliedRgbaColor::default(); (WIDTH * HEIGHT) as usize];
    slint::platform::update_timers_and_animations();
    let drew = window.draw_if_needed(|r| {
        r.render(&mut buf, WIDTH as usize);
    });
    assert!(drew, "window requested no repaint");
    buf
}

fn save_ppm(name: &str, buf: &[PremultipliedRgbaColor]) {
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    for p in buf {
        out.extend_from_slice(&[p.red, p.green, p.blue]);
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join(format!("settings-{name}.ppm")), out).expect("write snapshot");
}

/// Same render as a PNG under the cargo target tmp dir (viewable without a PPM tool).
fn save_png(name: &str, buf: &[PremultipliedRgbaColor], width: u32, height: u32) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let file = std::fs::File::create(dir.join(format!("settings-{name}.png"))).expect("png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = buf
        .iter()
        .flat_map(|p| [p.red, p.green, p.blue, p.alpha])
        .collect();
    enc.write_header()
        .expect("header")
        .write_image_data(&data)
        .expect("data");
}

fn distinct_colors(buf: &[PremultipliedRgbaColor]) -> usize {
    buf.iter()
        .map(|p| (p.red, p.green, p.blue))
        .collect::<HashSet<_>>()
        .len()
}

/// Every tab renders offscreen with non-trivial content, and tabs differ.
#[test]
fn test_each_tab_renders_offscreen() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    slint::platform::set_platform(Box::new(TestPlatform {
        window: window.clone(),
    }))
    .expect("platform set once");

    let f = common::fixture(None);
    *f.host.status.lock().unwrap() = HostStatus {
        app_version: Some("1.8.0".into()),
        update_action_title: "Check Now".into(),
        update_can_act: true,
        accounts: vec![AccountStatus {
            provider: ProviderId::Grok,
            signed_in: true,
            email: Some("me@example.com".into()),
            last_error: None,
        }],
        ..HostStatus::default()
    };
    *f.host.tokens.lock().unwrap() = (1..=9)
        .map(|n| tokenmon_core::storage::tokens::TokenRow {
            day: format!("2026-12-{n:02}").parse().unwrap(),
            provider: if n % 2 == 0 {
                ProviderId::Cursor
            } else {
                ProviderId::Claude
            },
            model: if n % 2 == 0 {
                "composer".into()
            } else {
                "claude-opus".into()
            },
            tokens: n * 15230,
        })
        .collect();
    let vm = Arc::new(SettingsViewModel::new(
        f.settings.clone(),
        f.host.clone(),
        f.dialog.clone(),
    ));
    let win = create_settings_window(vm).expect("window");
    win.show().expect("show");

    win.set_current_tab(3);
    win.set_board_enabled(true);
    win.set_board_id("ab".repeat(32).into());
    win.set_mcp_enabled(true);
    window.set_size(PhysicalSize::new(1024, 780));
    let mut wide = vec![PremultipliedRgbaColor::default(); 1024 * 780];
    slint::platform::update_timers_and_animations();
    assert!(window.draw_if_needed(|r| {
        r.render(&mut wide, 1024);
    }));
    assert!(distinct_colors(&wide) > 8);
    save_png("wide", &wide, 1024, 780);
    window.set_size(PhysicalSize::new(WIDTH, HEIGHT));
    win.set_board_enabled(false);
    win.set_board_id("".into());
    win.set_mcp_enabled(false);
    let mut renders = Vec::new();
    for (index, name) in ["general", "providers", "accounts", "data"]
        .iter()
        .enumerate()
    {
        win.set_current_tab(i32::try_from(index).expect("tab index fits"));
        let buf = render(&window);
        save_ppm(name, &buf);
        save_png(name, &buf, WIDTH, HEIGHT);
        assert!(
            distinct_colors(&buf) > 8,
            "{name} tab looks blank ({} colors)",
            distinct_colors(&buf)
        );
        renders.push(
            buf.iter()
                .map(|p| (p.red, p.green, p.blue))
                .collect::<Vec<_>>(),
        );
    }
    win.invoke_update_report();
    assert!(win.get_has_older());
    assert_eq!(win.get_token_total().as_str(), "685,350");
    win.set_report_provider(1);
    win.set_report_period(2);
    win.invoke_update_report();
    assert_eq!(win.get_token_total().as_str(), "380,750");
    assert!(!win.get_has_older());
    win.set_report_provider(0);
    win.set_report_period(0);
    win.invoke_update_report();
    for i in 0..renders.len() {
        for j in i + 1..renders.len() {
            assert!(
                renders[i] != renders[j],
                "tabs {i} and {j} rendered identically"
            );
        }
    }

    // Dark pass: same tabs, dark palette. Each must be clearly darker than its
    // light twin (a light-on-light or unchanged render would fail here) and
    // the PNGs are saved as `settings-<tab>-dark`.
    tokenmon_ui::settings::bind::apply_theme(&win, tokenmon_core::AppTheme::Dark);
    for (index, name) in ["general", "providers", "accounts", "data"]
        .iter()
        .enumerate()
    {
        win.set_current_tab(i32::try_from(index).expect("tab index fits"));
        let buf = render(&window);
        save_png(&format!("{name}-dark"), &buf, WIDTH, HEIGHT);
        let dark_mean = mean_luma(&buf);
        let light_mean = mean_luma_of(&renders[index]);
        assert!(
            dark_mean + 60.0 < light_mean,
            "{name}: dark render not darker (dark {dark_mean:.0}, light {light_mean:.0})"
        );
    }
}

fn luma(r: u8, g: u8, b: u8) -> f64 {
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

fn mean_luma(buf: &[PremultipliedRgbaColor]) -> f64 {
    buf.iter()
        .map(|p| luma(p.red, p.green, p.blue))
        .sum::<f64>()
        / buf.len() as f64
}

fn mean_luma_of(buf: &[(u8, u8, u8)]) -> f64 {
    buf.iter().map(|&(r, g, b)| luma(r, g, b)).sum::<f64>() / buf.len() as f64
}
