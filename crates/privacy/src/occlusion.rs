//! Pure, zero-I/O password-manager detection and visible-region occlusion math.
//!
//! Input contract: `windows_top_to_bottom` is ordered from frontmost (index 0)
//! to backmost. Only confirmed-opaque, visible, non-minimized, non-cloaked,
//! non-click-through, non-`WDA_EXCLUDEFROMCAPTURE` windows may occlude a
//! sensitive window behind them.
//!
//! Fail-closed on uncertainty:
//! - `exe_name: None` (unreadable process name) is treated as sensitive.
//! - `explorer.exe` with `title: None` (unreadable title) is treated as
//!   sensitive (could be `"Credential Manager"`).
//! - Unconfirmed opacity (`is_opaque_confirmed: false`) cannot occlude a
//!   sensitive window behind it.
//! - Unreadable `bounds: None` on a sensitive window returns
//!   [`MaskResult::DropFrame`].

/// Exact window title identifying Windows Credential Manager under
/// `explorer.exe` (English Windows).
pub const CREDENTIAL_MANAGER_TITLE: &str = "Credential Manager";

/// Default Windows password-manager and credential-prompt executables
/// (lowercase basenames matched against `QueryFullProcessImageNameW` output).
pub const DEFAULT_PASSWORD_MANAGERS: &[&str] = &[
    "1password.exe",
    "bitwarden.exe",
    "keepassxc.exe",
    "keepass.exe",
    "dashlane.exe",
    "lastpass.exe",
    "protonpass.exe",
    "credentialuibroker.exe",
];

/// Maximum number of disjoint mask rectangles before conservatively collapsing
/// remaining fragments into their bounding box (prevents pathological
/// fragmentation while never dropping mask coverage).
pub const MAX_MASK_RECTS: usize = 256;

/// Half-open screen rectangle `[left, right) x [top, bottom)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }

    #[must_use]
    pub fn intersection(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = self.right.min(other.right);
        let bottom = self.bottom.min(other.bottom);
        let r = Self {
            left,
            top,
            right,
            bottom,
        };
        r.is_valid().then_some(r)
    }

    /// Returns the disjoint rectangle(s) representing `self \ occluder`.
    #[must_use]
    pub fn subtract(self, occluder: Self) -> Vec<Self> {
        let Some(hit) = self.intersection(occluder) else {
            return if self.is_valid() {
                vec![self]
            } else {
                Vec::new()
            };
        };

        let mut parts = Vec::with_capacity(4);
        // Top strip.
        let top_rect = Self {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: hit.top,
        };
        if top_rect.is_valid() {
            parts.push(top_rect);
        }
        // Bottom strip.
        let bottom_rect = Self {
            left: self.left,
            top: hit.bottom,
            right: self.right,
            bottom: self.bottom,
        };
        if bottom_rect.is_valid() {
            parts.push(bottom_rect);
        }
        // Left middle strip.
        let left_rect = Self {
            left: self.left,
            top: hit.top,
            right: hit.left,
            bottom: hit.bottom,
        };
        if left_rect.is_valid() {
            parts.push(left_rect);
        }
        // Right middle strip.
        let right_rect = Self {
            left: hit.right,
            top: hit.top,
            right: self.right,
            bottom: hit.bottom,
        };
        if right_rect.is_valid() {
            parts.push(right_rect);
        }
        parts
    }

    fn bounding_union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// Snapshot metadata for one top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowSnapshot {
    pub hwnd: u64,
    /// Executable path or basename; `None` means unreadable (fail closed).
    pub exe_name: Option<String>,
    /// Window title; `None` means unreadable (fail closed for `explorer.exe`).
    pub title: Option<String>,
    /// Extended frame bounds; `None` means unreadable (fail closed).
    pub bounds: Option<Rect>,
    pub is_visible: bool,
    pub is_minimized: bool,
    pub is_cloaked: bool,
    /// `WS_EX_LAYERED | WS_EX_TRANSPARENT` click-through overlay.
    pub is_click_through_overlay: bool,
    /// `WDA_EXCLUDEFROMCAPTURE` window (never appears in capture).
    pub is_excluded_from_capture: bool,
    /// Confirmed opaque (not translucent/layered/unknown alpha).
    pub is_opaque_confirmed: bool,
}

/// User-configurable masking policy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OcclusionConfig {
    /// When `true`, built-in password managers are shown; custom
    /// `exclude_apps` remain masked.
    pub show_password_managers: bool,
    /// Additional executable basenames to always black out.
    pub exclude_apps: Vec<String>,
}

/// Output of occlusion math for one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaskResult {
    /// Disjoint rectangles (clipped to `frame_rect`) to black out.
    Mask(Vec<Rect>),
    /// Sensitive window bounds could not be determined safely; drop the frame.
    DropFrame,
}

/// Returns `true` when `window` must be masked (including uncertain cases).
#[must_use]
pub fn is_sensitive_window(window: &WindowSnapshot, config: &OcclusionConfig) -> bool {
    let Some(raw_exe) = window.exe_name.as_deref() else {
        return true;
    };
    let base = exe_basename_lower(raw_exe);
    if base.is_empty() {
        return true;
    }

    if config
        .exclude_apps
        .iter()
        .any(|ex| matches_exe_name(&base, &exe_basename_lower(ex)))
    {
        return true;
    }

    if config.show_password_managers {
        return false;
    }

    if DEFAULT_PASSWORD_MANAGERS
        .iter()
        .any(|pm| matches_exe_name(&base, pm))
    {
        return true;
    }

    if matches_exe_name(&base, "explorer.exe") {
        return match window.title.as_deref() {
            None => true,
            Some(title) => title.trim().eq_ignore_ascii_case(CREDENTIAL_MANAGER_TITLE),
        };
    }

    false
}

/// Computes exact visible sensitive rectangles to black out inside
/// `frame_rect` from a top-to-bottom Z-order snapshot.
#[must_use]
pub fn compute_mask_rects(
    windows_top_to_bottom: &[WindowSnapshot],
    frame_rect: Rect,
    config: &OcclusionConfig,
) -> MaskResult {
    if !frame_rect.is_valid() {
        return MaskResult::DropFrame;
    }

    let mut occluders: Vec<Rect> = Vec::new();
    let mut masks: Vec<Rect> = Vec::new();

    for win in windows_top_to_bottom {
        if !win.is_visible || win.is_minimized || win.is_cloaked || win.is_excluded_from_capture {
            continue;
        }

        if is_sensitive_window(win, config) {
            let Some(raw_bounds) = win.bounds else {
                return MaskResult::DropFrame;
            };
            if !raw_bounds.is_valid() {
                return MaskResult::DropFrame;
            }
            if let Some(clipped) = raw_bounds.intersection(frame_rect) {
                let mut visible_pieces = vec![clipped];
                for occ in &occluders {
                    let mut next = Vec::with_capacity(visible_pieces.len());
                    for piece in visible_pieces {
                        next.extend(piece.subtract(*occ));
                    }
                    visible_pieces = collapse_if_too_many(next);
                }
                masks.extend(visible_pieces);
                masks = collapse_if_too_many(masks);
            }
        }

        if win.is_opaque_confirmed
            && !win.is_click_through_overlay
            && let Some(bounds) = win.bounds
            && bounds.is_valid()
        {
            occluders.push(bounds);
        }
    }

    MaskResult::Mask(masks)
}

/// Combines window snapshots taken before and after frame readback so a vault
/// opening or closing mid-grab stays masked (or drops the frame if either
/// snapshot is uncertain).
#[must_use]
pub fn reconcile_before_after(
    before: &[WindowSnapshot],
    after: &[WindowSnapshot],
    frame_rect: Rect,
    config: &OcclusionConfig,
) -> MaskResult {
    let first = match compute_mask_rects(before, frame_rect, config) {
        MaskResult::Mask(rects) => rects,
        MaskResult::DropFrame => return MaskResult::DropFrame,
    };
    let second = match compute_mask_rects(after, frame_rect, config) {
        MaskResult::Mask(rects) => rects,
        MaskResult::DropFrame => return MaskResult::DropFrame,
    };

    let mut combined = first;
    combined.extend(second);
    MaskResult::Mask(collapse_if_too_many(combined))
}

fn collapse_if_too_many(rects: Vec<Rect>) -> Vec<Rect> {
    if rects.len() <= MAX_MASK_RECTS {
        return rects;
    }
    let Some(first) = rects.first().copied() else {
        return rects;
    };
    let union = rects[1..].iter().copied().fold(first, Rect::bounding_union);
    vec![union]
}

fn exe_basename_lower(exe: &str) -> String {
    exe.trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe.trim())
        .to_ascii_lowercase()
}

fn matches_exe_name(base_lower: &str, canonical: &str) -> bool {
    base_lower == canonical || base_lower == canonical.strip_suffix(".exe").unwrap_or(canonical)
}

#[cfg(test)]
mod tests {
    use super::{
        CREDENTIAL_MANAGER_TITLE, DEFAULT_PASSWORD_MANAGERS, MaskResult, OcclusionConfig, Rect,
        WindowSnapshot, compute_mask_rects, is_sensitive_window, reconcile_before_after,
    };

    fn win(
        hwnd: u64,
        exe: Option<&str>,
        title: Option<&str>,
        bounds: Option<Rect>,
    ) -> WindowSnapshot {
        WindowSnapshot {
            hwnd,
            exe_name: exe.map(str::to_owned),
            title: title.map(str::to_owned),
            bounds,
            is_visible: true,
            is_minimized: false,
            is_cloaked: false,
            is_click_through_overlay: false,
            is_excluded_from_capture: false,
            is_opaque_confirmed: true,
        }
    }

    const FRAME: Rect = Rect {
        left: 0,
        top: 0,
        right: 1000,
        bottom: 800,
    };

    #[test]
    fn detects_all_default_vaults_credential_manager_and_exclude_apps() {
        let cfg = OcclusionConfig::default();
        for pm in DEFAULT_PASSWORD_MANAGERS {
            let w = win(1, Some(pm), Some("Vault"), Some(FRAME));
            assert!(is_sensitive_window(&w, &cfg), "missed {pm}");
        }

        let cred_mgr = win(
            2,
            Some("C:\\Windows\\explorer.exe"),
            Some(CREDENTIAL_MANAGER_TITLE),
            Some(FRAME),
        );
        assert!(is_sensitive_window(&cred_mgr, &cfg));

        let cred_mgr_padded = win(
            22,
            Some("explorer.exe"),
            Some("  credential manager  "),
            Some(FRAME),
        );
        assert!(is_sensitive_window(&cred_mgr_padded, &cfg));

        let downloads = win(3, Some("explorer.exe"), Some("Downloads"), Some(FRAME));
        assert!(!is_sensitive_window(&downloads, &cfg));

        // Uncertain explorer title or missing exe name fails closed.
        let explorer_unknown = win(4, Some("explorer.exe"), None, Some(FRAME));
        assert!(is_sensitive_window(&explorer_unknown, &cfg));
        let unknown_exe = win(5, None, Some("Some Window"), Some(FRAME));
        assert!(is_sensitive_window(&unknown_exe, &cfg));

        // show_password_managers hides built-ins unless listed in exclude_apps.
        let show_cfg = OcclusionConfig {
            show_password_managers: true,
            exclude_apps: vec!["MySecretApp.exe".to_owned()],
        };
        let bw = win(6, Some("Bitwarden.exe"), Some("Vault"), Some(FRAME));
        assert!(!is_sensitive_window(&bw, &show_cfg));
        let excluded = win(7, Some("mysecretapp.exe"), Some("Secret"), Some(FRAME));
        assert!(is_sensitive_window(&excluded, &show_cfg));
    }

    #[test]
    fn subtracts_opaque_windows_only_and_ignores_overlays() {
        let cfg = OcclusionConfig::default();
        let vault_rect = Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        };
        let front_rect = Rect {
            left: 100,
            top: 100,
            right: 300,
            bottom: 400,
        };

        // Opaque window covers left half -> only right half [300, 500) is masked.
        let windows = [
            win(1, Some("notepad.exe"), Some("Doc"), Some(front_rect)),
            win(2, Some("1Password.exe"), Some("Vault"), Some(vault_rect)),
        ];
        assert_eq!(
            compute_mask_rects(&windows, FRAME, &cfg),
            MaskResult::Mask(vec![Rect {
                left: 300,
                top: 100,
                right: 500,
                bottom: 400,
            }])
        );

        // Fully covered vault -> zero masks.
        let fully_covered = [
            win(1, Some("notepad.exe"), Some("Doc"), Some(vault_rect)),
            win(2, Some("Bitwarden.exe"), Some("Vault"), Some(vault_rect)),
        ];
        assert_eq!(
            compute_mask_rects(&fully_covered, FRAME, &cfg),
            MaskResult::Mask(vec![])
        );

        // Click-through overlay and WDA_EXCLUDEFROMCAPTURE must NOT occlude.
        let mut click_through = win(1, Some("overlay.exe"), Some("HUD"), Some(vault_rect));
        click_through.is_click_through_overlay = true;
        let mut excluded_cap = win(2, Some("helldive.exe"), Some("Overlay"), Some(vault_rect));
        excluded_cap.is_excluded_from_capture = true;
        let mut translucent = win(3, Some("glass.exe"), Some("Glass"), Some(vault_rect));
        translucent.is_opaque_confirmed = false;

        let unoccluded = [
            click_through,
            excluded_cap,
            translucent,
            win(4, Some("KeePassXC.exe"), Some("DB"), Some(vault_rect)),
        ];
        assert_eq!(
            compute_mask_rects(&unoccluded, FRAME, &cfg),
            MaskResult::Mask(vec![vault_rect])
        );
    }

    #[test]
    fn drops_frame_on_uncertain_sensitive_bounds_and_unions_before_after() {
        let cfg = OcclusionConfig::default();
        let bad_vault = [win(1, Some("Bitwarden.exe"), Some("Vault"), None)];
        assert_eq!(
            compute_mask_rects(&bad_vault, FRAME, &cfg),
            MaskResult::DropFrame
        );

        let vault_rect = Rect {
            left: 50,
            top: 50,
            right: 250,
            bottom: 250,
        };
        let before = [win(1, Some("notepad.exe"), Some("Doc"), Some(FRAME))];
        let after = [win(
            1,
            Some("Bitwarden.exe"),
            Some("Vault"),
            Some(vault_rect),
        )];
        assert_eq!(
            reconcile_before_after(&before, &after, FRAME, &cfg),
            MaskResult::Mask(vec![vault_rect])
        );
        assert_eq!(
            reconcile_before_after(&before, &bad_vault, FRAME, &cfg),
            MaskResult::DropFrame
        );
    }
}
