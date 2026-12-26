//! Physical frame pixel <-> logical monitor CSS pixel conversion helper.
//!
//! Centralizes mixed-DPI multi-monitor math so the overlay, confirmation pill,
//! and pointer labels never drift on scaled or negative-origin displays.

#![forbid(unsafe_code)]

/// Monitor geometry reported by Windows (`origin` in physical virtual-screen px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorMetrics {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width_px: u32,
    pub height_px: u32,
    /// DPI scale factor (`1.0` = 96 DPI, `1.5` = 144 DPI, `2.0` = 192 DPI).
    pub scale: f64,
}

impl MonitorMetrics {
    /// Returns `true` when dimensions and scale are finite and strictly positive.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.width_px > 0 && self.height_px > 0 && self.scale.is_finite() && self.scale > 0.0
    }
}

/// Converts a physical virtual-screen point `(px_x, px_y)` to logical CSS
/// pixels relative to `monitor`'s top-left corner.
#[must_use]
pub fn physical_to_logical(monitor: MonitorMetrics, px_x: f64, px_y: f64) -> Option<(f64, f64)> {
    if !monitor.is_valid() || !px_x.is_finite() || !px_y.is_finite() {
        return None;
    }
    let lx = (px_x - f64::from(monitor.origin_x)) / monitor.scale;
    let ly = (px_y - f64::from(monitor.origin_y)) / monitor.scale;
    if !lx.is_finite() || !ly.is_finite() {
        return None;
    }
    Some((lx, ly))
}

/// Converts a logical CSS point `(lx, ly)` relative to `monitor`'s top-left
/// corner back to physical virtual-screen coordinates.
#[must_use]
pub fn logical_to_physical(monitor: MonitorMetrics, lx: f64, ly: f64) -> Option<(f64, f64)> {
    if !monitor.is_valid() || !lx.is_finite() || !ly.is_finite() {
        return None;
    }
    let px = f64::from(monitor.origin_x) + lx * monitor.scale;
    let py = f64::from(monitor.origin_y) + ly * monitor.scale;
    if !px.is_finite() || !py.is_finite() {
        return None;
    }
    Some((px, py))
}

/// Finds the monitor containing physical point `(px_x, px_y)` (half-open bounds).
#[must_use]
pub fn find_monitor_for_point(
    monitors: &[MonitorMetrics],
    px_x: f64,
    px_y: f64,
) -> Option<MonitorMetrics> {
    if !px_x.is_finite() || !px_y.is_finite() {
        return None;
    }
    monitors.iter().copied().find(|m| {
        if !m.is_valid() {
            return false;
        }
        let left = f64::from(m.origin_x);
        let top = f64::from(m.origin_y);
        let right = left + f64::from(m.width_px);
        let bottom = top + f64::from(m.height_px);
        px_x >= left && px_x < right && px_y >= top && px_y < bottom
    })
}

#[cfg(test)]
mod tests {
    use super::{MonitorMetrics, find_monitor_for_point, logical_to_physical, physical_to_logical};

    #[test]
    fn round_trips_primary_and_negative_secondary_monitors() {
        let primary = MonitorMetrics {
            origin_x: 0,
            origin_y: 0,
            width_px: 2560,
            height_px: 1440,
            scale: 1.25,
        };
        let secondary_left = MonitorMetrics {
            origin_x: -1920,
            origin_y: 120,
            width_px: 1920,
            height_px: 1080,
            scale: 1.5,
        };

        let (lx, ly) = physical_to_logical(secondary_left, -1020.0, 570.0).expect("valid");
        assert!((lx - 600.0).abs() < 1e-9);
        assert!((ly - 300.0).abs() < 1e-9);

        let (px, py) = logical_to_physical(secondary_left, lx, ly).expect("valid");
        assert!((px - -1020.0).abs() < 1e-9);
        assert!((py - 570.0).abs() < 1e-9);

        let found = find_monitor_for_point(&[primary, secondary_left], -1020.0, 570.0)
            .expect("secondary match");
        assert_eq!(found, secondary_left);
        assert!(find_monitor_for_point(&[primary, secondary_left], 2560.0, 0.0).is_none());
    }

    #[test]
    fn rejects_invalid_scale_dimensions_and_non_finite_coords() {
        let zero_scale = MonitorMetrics {
            origin_x: 0,
            origin_y: 0,
            width_px: 1920,
            height_px: 1080,
            scale: 0.0,
        };
        let nan_scale = MonitorMetrics {
            scale: f64::NAN,
            ..zero_scale
        };
        let valid = MonitorMetrics {
            scale: 1.0,
            ..zero_scale
        };

        assert!(physical_to_logical(zero_scale, 10.0, 10.0).is_none());
        assert!(logical_to_physical(nan_scale, 10.0, 10.0).is_none());
        assert!(physical_to_logical(valid, f64::INFINITY, 10.0).is_none());
        assert!(find_monitor_for_point(&[zero_scale], 10.0, 10.0).is_none());
    }
}
