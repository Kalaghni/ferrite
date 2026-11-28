//! FERRITE: turns XInput2 raw motion into mouse deltas.
//!
//! Upstream read the first two raw values as (dx, dy). Two things break that:
//!
//! - Raw values are packed: only valuators whose bit is set in the event's
//!   mask are present. A motion along y alone carries one value, which
//!   upstream took as dx.
//! - Some pointers report absolute positions, not movement: XWayland under
//!   WSLg (`xwayland-pointer`, 0..65535), VNC and RDP sessions, VMs and
//!   tablets. Upstream added each position to the mouse every event, so a
//!   grabbed mouse spun the view and pinned it to the floor.
//!
//! Absolute positions become deltas against the previous position of the same
//! device, scaled to screen pixels. Once any device has reported relative
//! motion, absolute devices are ignored: XWayland reports one movement on
//! both its absolute and its relative pointer, and counting both would double
//! it.
//!
//! No X11 types here, so the tests build alone:
//!
//! ```text
//! rustc --edition 2018 --test vendor/miniquad/src/native/linux_x11/raw_motion.rs -o target/raw-motion-tests.exe
//! ```

use std::collections::HashMap;

/// One valuator (axis) as XIQueryDevice describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub relative: bool,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Default)]
struct Source {
    axes: [Option<Axis>; 2],
    last: [Option<f64>; 2],
}

#[derive(Clone, Default)]
pub struct RawMotion {
    sources: HashMap<i32, Source>,
    relative_seen: bool,
}

/// Values for valuators 0 and 1, read from a packed raw event.
pub fn xy(mask: &[u8], values: &[f64]) -> [Option<f64>; 2] {
    let mut out = [None, None];
    let mut index = 0;
    for bit in 0..mask.len() * 8 {
        if mask[bit / 8] & (1 << (bit % 8)) == 0 {
            continue;
        }
        if bit < 2 {
            out[bit] = values.get(index).copied();
        } else {
            break;
        }
        index += 1;
    }
    out
}

impl RawMotion {
    pub fn knows(&self, source: i32) -> bool {
        self.sources.contains_key(&source)
    }

    /// Record a device's x and y valuators. `None` for an axis the device does
    /// not describe: it is then taken as relative, as upstream did.
    pub fn describe(&mut self, source: i32, axes: [Option<Axis>; 2]) {
        self.sources.insert(source, Source { axes, last: [None, None] });
    }

    /// The (dx, dy) in pixels for one raw event, or `None` to ignore it.
    pub fn motion(&mut self, source: i32, mask: &[u8], values: &[f64], screen: (f64, f64)) -> Option<(f64, f64)> {
        let values = xy(mask, values);
        let state = self.sources.entry(source).or_default();
        let size = [screen.0, screen.1];
        let mut delta = [0.0; 2];
        let mut relative = false;
        let mut absolute = false;
        for i in 0..2 {
            let Some(value) = values[i].filter(|v| v.is_finite()) else { continue };
            match state.axes[i] {
                Some(axis) if !axis.relative => {
                    absolute = true;
                    let range = axis.max - axis.min;
                    if let Some(last) = state.last[i] {
                        if range > 0.0 {
                            delta[i] = (value - last) * size[i] / range;
                        }
                    }
                    state.last[i] = Some(value);
                }
                _ => {
                    relative = true;
                    delta[i] = value;
                }
            }
        }
        if relative {
            self.relative_seen = true;
        }
        if !relative && !absolute || absolute && !relative && self.relative_seen {
            return None;
        }
        Some((delta[0], delta[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REL: Option<Axis> = Some(Axis { relative: true, min: -1.0, max: -1.0 });
    const ABS: Option<Axis> = Some(Axis { relative: false, min: 0.0, max: 65535.0 });
    const SCREEN: (f64, f64) = (1920.0, 1080.0);

    #[test]
    fn packed_values_follow_the_mask() {
        assert_eq!(xy(&[0b11, 0, 0, 0], &[3.0, -4.0]), [Some(3.0), Some(-4.0)]);
        // y alone: the first value belongs to valuator 1, not to x.
        assert_eq!(xy(&[0b10, 0, 0, 0], &[5.0]), [None, Some(5.0)]);
        assert_eq!(xy(&[0b01], &[2.0]), [Some(2.0), None]);
        // A scroll valuator (bit 2) after y does not shift x or y.
        assert_eq!(xy(&[0b101], &[1.0, 9.0]), [Some(1.0), None]);
        // A short or empty event never reads past what it carries.
        assert_eq!(xy(&[0b11], &[1.0]), [Some(1.0), None]);
        assert_eq!(xy(&[], &[]), [None, None]);
    }

    #[test]
    fn relative_motion_passes_through() {
        let mut m = RawMotion::default();
        m.describe(7, [REL, REL]);
        assert_eq!(m.motion(7, &[0b11], &[3.0, -2.0], SCREEN), Some((3.0, -2.0)));
        assert_eq!(m.motion(7, &[0b10], &[4.0], SCREEN), Some((0.0, 4.0)));
        assert_eq!(m.motion(7, &[0b100], &[1.0], SCREEN), None, "scroll alone is not motion");
    }

    #[test]
    fn undescribed_devices_count_as_relative() {
        let mut m = RawMotion::default();
        assert_eq!(m.motion(3, &[0b11], &[1.0, 1.0], SCREEN), Some((1.0, 1.0)));
    }

    #[test]
    fn absolute_positions_become_scaled_deltas() {
        let mut m = RawMotion::default();
        m.describe(6, [ABS, ABS]);
        // The first position only sets the reference: no jump.
        assert_eq!(m.motion(6, &[0b11], &[32767.5, 32767.5], SCREEN), Some((0.0, 0.0)));
        let (dx, dy) = m.motion(6, &[0b11], &[32767.5 + 65535.0 / 1920.0 * 10.0, 32767.5 - 65535.0 / 1080.0 * 4.0], SCREEN).unwrap();
        assert!((dx - 10.0).abs() < 1e-9 && (dy + 4.0).abs() < 1e-9, "{} {}", dx, dy);
        // Holding still is zero, not the position again.
        let (dx, dy) = m.motion(6, &[0b10], &[32767.5 - 65535.0 / 1080.0 * 4.0], SCREEN).unwrap();
        assert_eq!((dx, dy), (0.0, 0.0));
    }

    #[test]
    fn absolute_devices_are_dropped_once_a_relative_one_speaks() {
        let mut m = RawMotion::default();
        m.describe(6, [ABS, ABS]);
        m.describe(7, [REL, REL]);
        assert!(m.motion(6, &[0b11], &[100.0, 100.0], SCREEN).is_some());
        assert_eq!(m.motion(7, &[0b11], &[2.0, 1.0], SCREEN), Some((2.0, 1.0)));
        assert_eq!(m.motion(6, &[0b11], &[5000.0, 9000.0], SCREEN), None);
        assert_eq!(m.motion(7, &[0b01], &[-1.0], SCREEN), Some((-1.0, 0.0)));
    }

    #[test]
    fn garbage_values_are_ignored() {
        let mut m = RawMotion::default();
        m.describe(6, [Some(Axis { relative: false, min: 5.0, max: 5.0 }), ABS]);
        assert_eq!(m.motion(6, &[0b11], &[f64::NAN, 10.0], SCREEN), Some((0.0, 0.0)));
        assert_eq!(m.motion(6, &[0b11], &[7.0, f64::INFINITY], SCREEN), Some((0.0, 0.0)), "zero-width range");
    }
}
