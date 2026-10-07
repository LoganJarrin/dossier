//! Where the notch box goes. Pure geometry so it can be unit-tested; the
//! macOS side (`notch_macos`) reads the screen and applies the frame.
//!
//! Coordinates follow AppKit: points, origin at the bottom-left of the
//! primary display, y growing upwards. A screen's `safe_top` is the height of
//! the area under the notch (menu bar height on notch Macs, 0 elsewhere).

use serde::Serialize;

/// Width of the strip left and right of the notch that carries the indicators.
pub const EAR: f64 = 18.0;
/// How far the collapsed pill hangs below the notch.
pub const LIP: f64 = 0.0;
/// Collapsed size on displays without a notch (top-centre pill).
pub const FALLBACK_WIDTH: f64 = 120.0;
pub const FALLBACK_HEIGHT: f64 = 22.0;
/// Visible size of the expanded box, below the notch.
pub const EXPANDED_WIDTH: f64 = 330.0;
pub const EXPANDED_HEIGHT: f64 = 124.0;

/// What `notch_macos` reads from `NSScreen`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenMetrics {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// `NSScreen.safeAreaInsets.top`: 0 when there is no notch.
    pub safe_top: f64,
    /// Width of the notch itself, when the screen has one.
    pub notch_width: Option<f64>,
}

/// Static layout facts the notch webview needs to place its content.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NotchLayout {
    pub has_notch: bool,
    pub notch_width: f64,
    pub safe_top: f64,
    pub ear: f64,
    pub lip: f64,
    pub collapsed_width: f64,
    pub collapsed_height: f64,
    pub expanded_width: f64,
    pub expanded_height: f64,
}

impl Default for NotchLayout {
    fn default() -> Self {
        layout(&ScreenMetrics { x: 0.0, y: 0.0, width: 1440.0, height: 900.0, safe_top: 0.0, notch_width: None })
    }
}

/// Sent to the notch webview when the box expands or folds.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[tauri_specta(event_name = "ambient://notch")]
#[serde(rename_all = "camelCase")]
pub struct NotchState {
    pub expanded: bool,
    pub layout: NotchLayout,
}

/// A window frame in AppKit coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NotchFrame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The display the box lives on: the first one with a notch (the built-in
/// panel), else the first in the list (AppKit lists the primary display first).
pub fn pick_screen(screens: &[ScreenMetrics]) -> Option<ScreenMetrics> {
    screens.iter().copied().find(has_notch).or_else(|| screens.first().copied())
}

/// The notch width from the screen width and the two auxiliary top areas
/// (`NSScreen.auxiliaryTopLeftArea` / `…RightArea`), or `None` without a notch.
pub fn notch_width(screen_width: f64, safe_top: f64, left_width: f64, right_width: f64) -> Option<f64> {
    let w = screen_width - left_width - right_width;
    (safe_top > 0.0 && left_width > 0.0 && right_width > 0.0 && w > 0.0).then_some(w)
}

/// Whether `(px, py)` (AppKit coordinates) lies inside `f`.
pub fn contains(f: &NotchFrame, px: f64, py: f64) -> bool {
    px >= f.x && px <= f.x + f.width && py >= f.y && py <= f.y + f.height
}

fn has_notch(s: &ScreenMetrics) -> bool {
    s.safe_top > 0.0 && s.notch_width.map(|w| w > 0.0 && w < s.width).unwrap_or(false)
}

pub fn layout(s: &ScreenMetrics) -> NotchLayout {
    let notch = has_notch(s);
    let notch_width = if notch { s.notch_width.unwrap_or(0.0) } else { 0.0 };
    let safe_top = if notch { s.safe_top } else { 0.0 };
    let (collapsed_width, collapsed_height) = if notch {
        (notch_width + 2.0 * EAR, safe_top + LIP)
    } else {
        (FALLBACK_WIDTH, FALLBACK_HEIGHT)
    };
    NotchLayout {
        has_notch: notch,
        notch_width,
        safe_top,
        ear: EAR,
        lip: LIP,
        collapsed_width: collapsed_width.min(s.width),
        collapsed_height,
        expanded_width: EXPANDED_WIDTH.max(collapsed_width).min(s.width),
        expanded_height: EXPANDED_HEIGHT + safe_top,
    }
}

/// The frame for the collapsed pill or the expanded box, centred on the
/// screen's top edge so the part under the notch stays hidden behind it.
pub fn frame(s: &ScreenMetrics, expanded: bool) -> NotchFrame {
    let l = layout(s);
    let (width, height) = if expanded {
        (l.expanded_width, l.expanded_height)
    } else {
        (l.collapsed_width, l.collapsed_height)
    };
    NotchFrame {
        x: (s.x + (s.width - width) / 2.0).round(),
        y: (s.y + s.height - height).round(),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mbp14() -> ScreenMetrics {
        ScreenMetrics { x: 0.0, y: 0.0, width: 1512.0, height: 982.0, safe_top: 32.0, notch_width: Some(200.0) }
    }

    fn external() -> ScreenMetrics {
        ScreenMetrics { x: 0.0, y: 0.0, width: 1920.0, height: 1080.0, safe_top: 0.0, notch_width: None }
    }

    #[test]
    fn collapsed_pill_wraps_the_notch_with_ears() {
        let l = layout(&mbp14());
        assert!(l.has_notch);
        assert_eq!(l.collapsed_width, 236.0);
        assert_eq!(l.collapsed_height, 32.0);
        let f = frame(&mbp14(), false);
        assert_eq!(f, NotchFrame { x: 638.0, y: 950.0, width: 236.0, height: 32.0 });
    }

    #[test]
    fn expanded_box_keeps_its_visible_area_below_the_notch() {
        let f = frame(&mbp14(), true);
        assert_eq!(f.width, 330.0);
        assert_eq!(f.height, 156.0, "124 visible + 32 under the notch");
        assert_eq!(f.x, 591.0);
        assert_eq!(f.y, 982.0 - 156.0);
    }

    #[test]
    fn displays_without_a_notch_fall_back_to_a_top_centre_pill() {
        let l = layout(&external());
        assert!(!l.has_notch);
        assert_eq!((l.collapsed_width, l.collapsed_height), (120.0, 22.0));
        assert_eq!(l.expanded_height, 124.0);
        assert_eq!(frame(&external(), false), NotchFrame { x: 900.0, y: 1058.0, width: 120.0, height: 22.0 });
    }

    #[test]
    fn safe_area_without_a_notch_width_is_not_a_notch() {
        let odd = ScreenMetrics { notch_width: Some(0.0), ..mbp14() };
        assert!(!layout(&odd).has_notch);
        let wider_than_screen = ScreenMetrics { notch_width: Some(5000.0), ..mbp14() };
        assert!(!layout(&wider_than_screen).has_notch);
    }

    #[test]
    fn secondary_screen_offsets_are_preserved() {
        let s = ScreenMetrics { x: 1512.0, y: -200.0, ..mbp14() };
        let f = frame(&s, false);
        assert_eq!(f.x, 1512.0 + 638.0);
        assert_eq!(f.y, -200.0 + 950.0);
    }

    #[test]
    fn picks_the_notched_display_even_when_it_is_not_primary() {
        let ext = external();
        let built_in = ScreenMetrics { x: -1512.0, ..mbp14() };
        assert_eq!(pick_screen(&[ext, built_in]), Some(built_in));
        assert_eq!(pick_screen(&[ext]), Some(ext));
        assert_eq!(pick_screen(&[]), None);
    }

    #[test]
    fn notch_width_comes_from_the_auxiliary_areas() {
        // 14" MacBook Pro: 1512 wide, ears of 656 + 656 leave a 200 pt notch.
        assert_eq!(notch_width(1512.0, 32.0, 656.0, 656.0), Some(200.0));
        assert_eq!(notch_width(1920.0, 0.0, 0.0, 0.0), None, "no safe area, no notch");
        assert_eq!(notch_width(1512.0, 32.0, 0.0, 0.0), None, "no auxiliary areas");
        assert_eq!(notch_width(1000.0, 32.0, 600.0, 600.0), None);
    }

    #[test]
    fn hit_testing_includes_the_edges() {
        let f = frame(&mbp14(), false);
        assert!(contains(&f, f.x, f.y));
        assert!(contains(&f, f.x + f.width, f.y + f.height));
        assert!(contains(&f, 756.0, 970.0), "centre of the notch");
        assert!(!contains(&f, f.x - 1.0, f.y));
        assert!(!contains(&f, 756.0, f.y - 1.0), "below the pill");
    }

    #[test]
    fn the_box_is_compact() {
        let l = layout(&mbp14());
        assert!(l.expanded_width <= 340.0 && l.expanded_height - l.safe_top <= 130.0);
        assert_eq!(l.collapsed_height, l.safe_top, "the folded pill stays inside the menu bar");
    }

    #[test]
    fn tiny_screens_clamp_the_width() {
        let s = ScreenMetrics { width: 300.0, ..mbp14() };
        let l = layout(&s);
        assert_eq!(l.collapsed_width, 236.0);
        assert_eq!(l.expanded_width, 300.0);
    }
}
