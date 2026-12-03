use std::f64::consts::PI;

pub fn wrap_pi(a: f64) -> f64 {
    let mut x = (a + PI) % (2.0 * PI);
    if x < 0.0 {
        x += 2.0 * PI;
    }
    x - PI
}

/// Time of closest horizontal approach and the miss distance.
/// Time is clamped to `>= 0` (already-past approaches report 0).
pub fn horizontal_cpa(p0: [f64; 2], v0: [f64; 2], p1: [f64; 2], v1: [f64; 2]) -> (f64, f64) {
    let dpx = p1[0] - p0[0];
    let dpy = p1[1] - p0[1];
    let dvx = v1[0] - v0[0];
    let dvy = v1[1] - v0[1];
    let dv2 = dvx * dvx + dvy * dvy;
    let t = if dv2 < 1e-9 {
        0.0
    } else {
        (-(dpx * dvx + dpy * dvy) / dv2).max(0.0)
    };
    let mx = dpx + dvx * t;
    let my = dpy + dvy * t;
    (t, mx.hypot(my))
}

pub fn vertical_at(u0: f64, vu0: f64, u1: f64, vu1: f64, t: f64) -> f64 {
    ((u1 + vu1 * t) - (u0 + vu0 * t)).abs()
}

/// Point `advance` meters ahead of the closest point on the polyline.
pub fn route_lookahead(east: f64, north: f64, route: &[[f64; 3]], advance: f64) -> [f64; 3] {
    if route.is_empty() {
        return [east, north, 0.0];
    }
    if route.len() == 1 {
        return route[0];
    }
    let mut best_d2 = f64::MAX;
    let mut best_i = 0usize;
    let mut best_t = 0.0;
    for i in 0..route.len() - 1 {
        let a = route[i];
        let b = route[i + 1];
        let abx = b[0] - a[0];
        let aby = b[1] - a[1];
        let ab2 = abx * abx + aby * aby;
        let t = if ab2 < 1e-9 {
            0.0
        } else {
            (((east - a[0]) * abx + (north - a[1]) * aby) / ab2).clamp(0.0, 1.0)
        };
        let px = a[0] + abx * t;
        let py = a[1] + aby * t;
        let d2 = (px - east).powi(2) + (py - north).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best_i = i;
            best_t = t;
        }
    }
    let a = route[best_i];
    let b = route[best_i + 1];
    let px = a[0] + (b[0] - a[0]) * best_t;
    let py = a[1] + (b[1] - a[1]) * best_t;
    let pz = a[2] + (b[2] - a[2]) * best_t;
    let mut remain = advance.max(0.0);
    let seg_left = (b[0] - px).hypot(b[1] - py);
    if remain <= seg_left || best_i + 1 >= route.len() - 1 && remain <= seg_left {
        let f = if seg_left < 1e-9 {
            0.0
        } else {
            remain / seg_left
        };
        return [
            px + (b[0] - px) * f,
            py + (b[1] - py) * f,
            pz + (b[2] - pz) * f,
        ];
    }
    remain -= seg_left;
    let mut i = best_i + 1;
    while i + 1 < route.len() {
        let a = route[i];
        let b = route[i + 1];
        let seglen = (b[0] - a[0]).hypot(b[1] - a[1]);
        if remain <= seglen || i + 2 >= route.len() {
            let f = if seglen < 1e-9 {
                0.0
            } else {
                (remain / seglen).min(1.0)
            };
            return [
                a[0] + (b[0] - a[0]) * f,
                a[1] + (b[1] - a[1]) * f,
                a[2] + (b[2] - a[2]) * f,
            ];
        }
        remain -= seglen;
        i += 1;
    }
    let _ = (px, py, pz);
    route[route.len() - 1]
}

pub fn track_to(east: f64, north: f64, target: [f64; 3]) -> f64 {
    let de = target[0] - east;
    let dn = target[1] - north;
    if de.hypot(dn) < 1e-3 {
        0.0
    } else {
        dn.atan2(de)
    }
}

pub fn altitude_rate(current: f64, target: f64, max_climb: f64) -> f64 {
    ((target - current) * 0.5).clamp(-max_climb, max_climb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_is_principal() {
        assert!((wrap_pi(3.5 * PI) - (-0.5 * PI)).abs() < 1e-9);
        assert!((wrap_pi(-3.5 * PI) - (0.5 * PI)).abs() < 1e-9);
    }

    #[test]
    fn cpa_head_on_is_midpoint() {
        let (t, miss) = horizontal_cpa([0.0, 0.0], [10.0, 0.0], [100.0, 0.0], [-10.0, 0.0]);
        assert!((t - 5.0).abs() < 1e-9);
        assert!(miss < 1e-6);
    }
}
