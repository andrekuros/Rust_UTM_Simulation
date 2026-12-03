use std::collections::HashMap;

use crate::geom::wrap_pi;
use crate::kernel::StepKernel;
use crate::types::{CommandBuffers, CraftBuffers, KernelParams};

#[derive(Default)]
pub struct CpuKernel {
    pairs: Vec<(u32, u32)>,
    buckets: HashMap<(i32, i32, i32), Vec<u32>>,
}

impl StepKernel for CpuKernel {
    fn step(
        &mut self,
        craft: &mut CraftBuffers,
        cmd: &CommandBuffers,
        params: &KernelParams,
    ) -> &[(u32, u32)] {
        let n = craft.len();
        let mut new_e = vec![0.0; n];
        let mut new_n = vec![0.0; n];
        let mut new_u = vec![0.0; n];
        for i in 0..n {
            if craft.active[i] == 0 {
                new_e[i] = craft.vel_e[i];
                new_n[i] = craft.vel_n[i];
                new_u[i] = craft.vel_u[i];
                continue;
            }
            let (ve, vn, vu) = integrate_velocity(
                craft.vel_e[i],
                craft.vel_n[i],
                craft.vel_u[i],
                cmd.track[i],
                cmd.speed[i],
                cmd.vertical[i],
                params,
            );
            new_e[i] = ve;
            new_n[i] = vn;
            new_u[i] = vu;
        }

        self.pairs.clear();
        self.collect_pairs(craft, &new_e, &new_n, &new_u, params);

        for i in 0..n {
            if craft.active[i] == 0 {
                continue;
            }
            craft.east[i] += new_e[i] * params.dt;
            craft.north[i] += new_n[i] * params.dt;
            craft.up[i] += new_u[i] * params.dt;
            craft.vel_e[i] = new_e[i];
            craft.vel_n[i] = new_n[i];
            craft.vel_u[i] = new_u[i];
        }
        &self.pairs
    }
}

fn integrate_velocity(
    ve: f64,
    vn: f64,
    vu: f64,
    cmd_track: f64,
    cmd_speed: f64,
    cmd_vs: f64,
    params: &KernelParams,
) -> (f64, f64, f64) {
    let spd = ve.hypot(vn);
    let current_track = if spd > 0.3 { vn.atan2(ve) } else { cmd_track };
    let mut d_track = wrap_pi(cmd_track - current_track);
    let max_d = params.max_turn_rate * params.dt;
    d_track = d_track.clamp(-max_d, max_d);
    let track = current_track + d_track;

    let cmd_spd = cmd_speed.clamp(params.min_speed, params.max_speed);
    let mut d_spd = cmd_spd - spd;
    let max_d_spd = params.max_accel * params.dt;
    d_spd = d_spd.clamp(-max_d_spd, max_d_spd);
    let new_spd = (spd + d_spd).clamp(params.min_speed, params.max_speed);

    let cmd_vu = cmd_vs.clamp(-params.max_climb, params.max_climb);
    let d_vu = (cmd_vu - vu).clamp(-params.max_climb * params.dt, params.max_climb * params.dt);
    let new_vu = vu + d_vu;

    (new_spd * track.cos(), new_spd * track.sin(), new_vu)
}

impl CpuKernel {
    fn collect_pairs(
        &mut self,
        craft: &CraftBuffers,
        new_e: &[f64],
        new_n: &[f64],
        new_u: &[f64],
        params: &KernelParams,
    ) {
        // Cell size covers every pair that can enter the scoring cylinder
        // during this step, so a 3×3×3 neighborhood is a complete broadphase.
        // The grid is three-dimensional: aircraft that share a horizontal
        // column and are separated in altitude do not share a cell.
        let h = (params.los_h + 2.0 * params.max_speed * params.dt).max(1.0);
        let v = (params.los_v + 2.0 * params.max_climb * params.dt).max(1.0);
        self.buckets.clear();
        let n = craft.len();
        for i in 0..n {
            if craft.active[i] == 0 {
                continue;
            }
            let key = cell(craft.east[i], craft.north[i], craft.up[i], h, v);
            self.buckets.entry(key).or_default().push(i as u32);
        }
        let keys: Vec<(i32, i32, i32)> = self.buckets.keys().copied().collect();
        for key in keys {
            let Some(here) = self.buckets.get(&key).cloned() else {
                continue;
            };
            if here.is_empty() {
                continue;
            }
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let nk = (key.0 + dx, key.1 + dy, key.2 + dz);
                        // Visit each unordered cell pair once.
                        if nk < key {
                            continue;
                        }
                        let Some(there) = self.buckets.get(&nk) else {
                            continue;
                        };
                        for &ia in &here {
                            for &ib in there {
                                if ia == ib || (nk == key && ia >= ib) {
                                    continue;
                                }
                                let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                                let a = lo as usize;
                                let b = hi as usize;
                                if segments_lose(
                                    [craft.east[a], craft.north[a]],
                                    [new_e[a], new_n[a]],
                                    craft.up[a],
                                    new_u[a],
                                    [craft.east[b], craft.north[b]],
                                    [new_e[b], new_n[b]],
                                    craft.up[b],
                                    new_u[b],
                                    params.dt,
                                    params.los_h,
                                    params.los_v,
                                ) {
                                    self.pairs.push((lo, hi));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn cell(e: f64, n: f64, u: f64, h: f64, v: f64) -> (i32, i32, i32) {
    (
        (e / h).floor() as i32,
        (n / h).floor() as i32,
        (u / v).floor() as i32,
    )
}

/// True when horizontal distance `< los_h` and vertical distance `< los_v`
/// at the same time somewhere in `[0, dt]`.
fn segments_lose(
    p0: [f64; 2],
    v0: [f64; 2],
    u0: f64,
    vu0: f64,
    p1: [f64; 2],
    v1: [f64; 2],
    u1: f64,
    vu1: f64,
    dt: f64,
    los_h: f64,
    los_v: f64,
) -> bool {
    let h = close_interval_disk(sub2(p1, p0), sub2(v1, v0), los_h);
    let v = close_interval_abs(u1 - u0, vu1 - vu0, los_v);
    intervals_overlap(h, v, dt)
}

fn close_interval_disk(dp: [f64; 2], dv: [f64; 2], r: f64) -> Option<(f64, f64)> {
    let a = dot2(dv, dv);
    let b = 2.0 * dot2(dp, dv);
    let c = dot2(dp, dp) - r * r;
    if a < 1e-12 {
        return if c < 0.0 {
            Some((0.0, f64::INFINITY))
        } else {
            None
        };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let t0 = (-b - s) / (2.0 * a);
    let t1 = (-b + s) / (2.0 * a);
    Some((t0, t1))
}

fn close_interval_abs(du: f64, dvu: f64, r: f64) -> Option<(f64, f64)> {
    if dvu.abs() < 1e-12 {
        return if du.abs() < r {
            Some((0.0, f64::INFINITY))
        } else {
            None
        };
    }
    let t1 = (-r - du) / dvu;
    let t2 = (r - du) / dvu;
    Some((t1.min(t2), t1.max(t2)))
}

fn intervals_overlap(a: Option<(f64, f64)>, b: Option<(f64, f64)>, window: f64) -> bool {
    let (Some((a0, a1)), Some((b0, b1))) = (a, b) else {
        return false;
    };
    let lo = a0.max(b0).max(0.0);
    let hi = a1.min(b1).min(window);
    lo < hi
}

fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::StepKernel;

    fn params(dt: f64) -> KernelParams {
        KernelParams {
            dt,
            min_speed: 0.0,
            max_speed: 50.0,
            max_climb: 10.0,
            max_turn_rate: 40.0_f64.to_radians(),
            max_accel: 100.0,
            los_h: 20.0,
            los_v: 10.0,
        }
    }

    fn pair(east: f64, north: f64, up: f64, ve: f64, vn: f64, vu: f64) -> CraftBuffers {
        CraftBuffers {
            east: vec![0.0, east],
            north: vec![0.0, north],
            up: vec![50.0, up],
            vel_e: vec![0.0, ve],
            vel_n: vec![0.0, vn],
            vel_u: vec![0.0, vu],
            active: vec![1, 1],
        }
    }

    #[test]
    fn counts_horizontal_loss_and_ignores_vertical_stack() {
        let mut kernel = CpuKernel::default();
        let mut close = pair(10.0, 0.0, 50.0, 0.0, 0.0, 0.0);
        let cmd = CommandBuffers {
            track: vec![0.0, 0.0],
            speed: vec![0.0, 0.0],
            vertical: vec![0.0, 0.0],
        };
        let p = params(0.5);
        let n = kernel.step(&mut close, &cmd, &p).len();
        assert_eq!(n, 1);

        let mut stacked = pair(0.0, 0.0, 80.0, 0.0, 0.0, 0.0);
        let mut kernel = CpuKernel::default();
        let n = kernel.step(&mut stacked, &cmd, &p).len();
        assert_eq!(n, 0);
    }

    #[test]
    fn counts_a_pass_that_only_meets_inside_the_step() {
        let mut craft = CraftBuffers {
            east: vec![0.0, 30.0],
            north: vec![0.0, 0.0],
            up: vec![50.0, 50.0],
            vel_e: vec![40.0, -40.0],
            vel_n: vec![0.0, 0.0],
            vel_u: vec![0.0, 0.0],
            active: vec![1, 1],
        };
        let cmd = CommandBuffers {
            track: vec![0.0, std::f64::consts::PI],
            speed: vec![40.0, 40.0],
            vertical: vec![0.0, 0.0],
        };
        let mut kernel = CpuKernel::default();
        let n = kernel.step(&mut craft, &cmd, &params(1.0)).len();
        assert_eq!(
            n, 1,
            "endpoints are outside the cylinder, the crossing is not"
        );
        assert!((craft.east[0] - 40.0).abs() < 1e-6);
        assert!((craft.east[1] + 10.0).abs() < 1e-6);
    }

    #[test]
    fn turn_rate_limits_the_step() {
        let mut craft = CraftBuffers {
            east: vec![0.0],
            north: vec![0.0],
            up: vec![0.0],
            vel_e: vec![10.0],
            vel_n: vec![0.0],
            vel_u: vec![0.0],
            active: vec![1],
        };
        let cmd = CommandBuffers {
            track: vec![std::f64::consts::FRAC_PI_2],
            speed: vec![10.0],
            vertical: vec![0.0],
        };
        let mut kernel = CpuKernel::default();
        let p = params(0.5);
        kernel.step(&mut craft, &cmd, &p);
        let track = craft.vel_n[0].atan2(craft.vel_e[0]);
        let max_d = p.max_turn_rate * p.dt;
        assert!((track - max_d).abs() < 1e-6, "track {track} max {max_d}");
    }
}
