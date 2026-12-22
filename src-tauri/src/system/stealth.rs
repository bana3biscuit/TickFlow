//! Stealth & anti-accidental-restore utilities for Windows.

use std::time::{Duration, Instant};

/// Tracks boss-key hiding and double-tap anti-accidental restore.
#[derive(Debug, Default)]
pub struct BossKeyGuard {
    hidden_by_boss_key: bool,
    last_restore_tap: Option<Instant>,
    double_tap_window_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossKeyAction {
    Hide,
    ArmedForRestore,
    Restore,
}

impl BossKeyGuard {
    pub fn new(double_tap_window_ms: u64) -> Self {
        Self {
            hidden_by_boss_key: false,
            last_restore_tap: None,
            double_tap_window_ms,
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden_by_boss_key
    }

    pub fn mark_hidden(&mut self) {
        self.hidden_by_boss_key = true;
        self.last_restore_tap = None;
    }

    pub fn mark_visible(&mut self) {
        self.hidden_by_boss_key = false;
        self.last_restore_tap = None;
    }

    /// Process a boss-key press.
    /// When visible -> Hide immediately.
    /// When hidden & double_tap_required -> require 2 presses within window to Restore.
    pub fn on_boss_key_press(&mut self, double_tap_required: bool, now: Instant) -> BossKeyAction {
        if !self.hidden_by_boss_key {
            self.hidden_by_boss_key = true;
            self.last_restore_tap = None;
            return BossKeyAction::Hide;
        }

        if !double_tap_required {
            self.hidden_by_boss_key = false;
            self.last_restore_tap = None;
            return BossKeyAction::Restore;
        }

        if let Some(prev) = self.last_restore_tap {
            if now.duration_since(prev) <= Duration::from_millis(self.double_tap_window_ms) {
                self.hidden_by_boss_key = false;
                self.last_restore_tap = None;
                return BossKeyAction::Restore;
            }
        }

        self.last_restore_tap = Some(now);
        BossKeyAction::ArmedForRestore
    }
}

/// Enable or disable Windows screen-capture / screen-sharing exclusion (WDA_EXCLUDEFROMCAPTURE).
#[cfg(windows)]
pub fn set_window_exclude_from_capture(hwnd_isize: isize, exclude: bool) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    let hwnd = HWND(hwnd_isize as *mut core::ffi::c_void);
    let affinity = if exclude {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };

    unsafe {
        SetWindowDisplayAffinity(hwnd, affinity)
            .map_err(|e| format!("SetWindowDisplayAffinity failed: {e}"))
    }
}

#[cfg(not(windows))]
pub fn set_window_exclude_from_capture(_hwnd_isize: isize, _exclude: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boss_key_requires_double_tap_to_restore() {
        let mut guard = BossKeyGuard::new(400);
        let t0 = Instant::now();

        assert_eq!(guard.on_boss_key_press(true, t0), BossKeyAction::Hide);
        assert!(guard.is_hidden());

        // Single tap arms restore but does not show
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(
            guard.on_boss_key_press(true, t1),
            BossKeyAction::ArmedForRestore
        );
        assert!(guard.is_hidden());

        // Second tap within 400ms restores
        let t2 = t1 + Duration::from_millis(250);
        assert_eq!(guard.on_boss_key_press(true, t2), BossKeyAction::Restore);
        assert!(!guard.is_hidden());
    }

    #[test]
    fn boss_key_timeout_rearms_without_restoring() {
        let mut guard = BossKeyGuard::new(400);
        let t0 = Instant::now();
        guard.on_boss_key_press(true, t0);

        let t1 = t0 + Duration::from_secs(1);
        assert_eq!(
            guard.on_boss_key_press(true, t1),
            BossKeyAction::ArmedForRestore
        );

        let t2 = t1 + Duration::from_millis(600);
        assert_eq!(
            guard.on_boss_key_press(true, t2),
            BossKeyAction::ArmedForRestore
        );
        assert!(guard.is_hidden());
    }
}
