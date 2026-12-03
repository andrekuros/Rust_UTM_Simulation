use crate::daa::DaaMethod;
use crate::geom::{altitude_rate, horizontal_cpa, vertical_at};
use crate::types::{Constraints, Maneuver, Ownship, Traffic};

/// Reciprocal velocity obstacles (van den Berg et al., RSS 2011).
///
/// Horizontal half-planes are solved with a linear program. Each aircraft
/// takes half of the relative-velocity correction, so the other aircraft is
/// assumed to run ORCA as well.
pub struct Orca {
    pub time_horizon_s: f64,
    pub radius_m: f64,
    pub dt_s: f64,
}

impl Default for Orca {
    fn default() -> Self {
        Self {
            time_horizon_s: 8.0,
            radius_m: 12.0,
            dt_s: 0.5,
        }
    }
}

impl DaaMethod for Orca {
    fn name(&self) -> &'static str {
        "orca"
    }

    fn parameters(&self) -> String {
        format!(
            "time horizon {:.0} s, radius {:.0} m, reciprocal half-planes",
            self.time_horizon_s, self.radius_m
        )
    }

    fn resolve(&self, own: &Ownship, traffic: &[Traffic], constraints: &Constraints) -> Maneuver {
        let pref = [
            own.preferred_speed * own.preferred_track.cos(),
            own.preferred_speed * own.preferred_track.sin(),
        ];
        let neighbors: Vec<Neighbor> = traffic
            .iter()
            .map(|t| Neighbor {
                pos: [t.east, t.north],
                vel: [t.vel_e, t.vel_n],
                radius: self.radius_m,
            })
            .collect();
        let vel = orca_velocity(
            [own.east, own.north],
            [own.vel_e, own.vel_n],
            pref,
            &neighbors,
            self.radius_m,
            self.time_horizon_s,
            constraints.limits.max_speed,
            self.dt_s,
        );
        let speed = vel[0].hypot(vel[1]);
        let track = if speed < 0.2 {
            own.preferred_track
        } else {
            vel[1].atan2(vel[0])
        };
        let mut vs = altitude_rate(own.up, own.preferred_alt, constraints.limits.max_climb);
        if let Some(t) = traffic.iter().min_by(|a, b| {
            let da = (a.east - own.east).hypot(a.north - own.north);
            let db = (b.east - own.east).hypot(b.north - own.north);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            let (tau, h) = horizontal_cpa(
                [own.east, own.north],
                vel,
                [t.east, t.north],
                [t.vel_e, t.vel_n],
            );
            let v = vertical_at(
                own.up,
                own.vel_u,
                t.up,
                t.vel_u,
                tau.min(self.time_horizon_s),
            );
            if tau <= self.time_horizon_s && h < self.radius_m * 2.0 && v < 12.0 {
                let sign = if (own.up - t.up).abs() < 1.0 {
                    if own.id < t.id {
                        1.0
                    } else {
                        -1.0
                    }
                } else {
                    (own.up - t.up).signum()
                };
                vs = sign * constraints.limits.max_climb.min(2.0);
            }
        }
        Maneuver::track(track, speed, vs)
    }
}

struct Neighbor {
    pos: [f64; 2],
    vel: [f64; 2],
    radius: f64,
}

#[derive(Clone, Copy)]
struct Line {
    point: [f64; 2],
    direction: [f64; 2],
}

fn orca_velocity(
    pos: [f64; 2],
    vel: [f64; 2],
    pref: [f64; 2],
    neighbors: &[Neighbor],
    radius: f64,
    tau: f64,
    max_speed: f64,
    dt: f64,
) -> [f64; 2] {
    let mut lines = Vec::with_capacity(neighbors.len());
    let inv_tau = 1.0 / tau.max(1e-3);
    let inv_dt = 1.0 / dt.max(1e-3);
    for other in neighbors {
        let rel_pos = [other.pos[0] - pos[0], other.pos[1] - pos[1]];
        let rel_vel = [vel[0] - other.vel[0], vel[1] - other.vel[1]];
        let dist_sq = dot(rel_pos, rel_pos);
        let combined = radius + other.radius;
        let combined_sq = combined * combined;
        let (direction, u) = if dist_sq > combined_sq {
            let w = [
                rel_vel[0] - inv_tau * rel_pos[0],
                rel_vel[1] - inv_tau * rel_pos[1],
            ];
            let w_len_sq = dot(w, w);
            let dot1 = dot(w, rel_pos);
            if dot1 < 0.0 && dot1 * dot1 > combined_sq * w_len_sq {
                let w_len = w_len_sq.sqrt().max(1e-8);
                let unit_w = [w[0] / w_len, w[1] / w_len];
                let direction = [unit_w[1], -unit_w[0]];
                let u = scale(unit_w, combined * inv_tau - w_len);
                (direction, u)
            } else {
                let leg = (dist_sq - combined_sq).max(0.0).sqrt();
                let direction = if det(rel_pos, w) > 0.0 {
                    scale(
                        [
                            rel_pos[0] * leg - rel_pos[1] * combined,
                            rel_pos[0] * combined + rel_pos[1] * leg,
                        ],
                        1.0 / dist_sq,
                    )
                } else {
                    scale(
                        [
                            -(rel_pos[0] * leg + rel_pos[1] * combined),
                            -(-rel_pos[0] * combined + rel_pos[1] * leg),
                        ],
                        1.0 / dist_sq,
                    )
                };
                let u = sub(scale(direction, dot(rel_vel, direction)), rel_vel);
                (direction, u)
            }
        } else {
            let w = [
                rel_vel[0] - inv_dt * rel_pos[0],
                rel_vel[1] - inv_dt * rel_pos[1],
            ];
            let w_len = dot(w, w).sqrt();
            let unit_w = if w_len < 1e-8 {
                if dist_sq > 1e-8 {
                    scale(rel_pos, 1.0 / dist_sq.sqrt())
                } else {
                    [0.0, 1.0]
                }
            } else {
                [w[0] / w_len, w[1] / w_len]
            };
            let direction = [unit_w[1], -unit_w[0]];
            let u = scale(unit_w, combined * inv_dt - w_len.max(1e-8));
            (direction, u)
        };
        lines.push(Line {
            point: add(vel, scale(u, 0.5)),
            direction,
        });
    }
    let mut result = [0.0; 2];
    let fail = linear_program2(&lines, max_speed, pref, false, &mut result);
    if fail < lines.len() {
        linear_program3(&lines, 0, fail, max_speed, &mut result);
    }
    result
}

fn linear_program1(
    lines: &[Line],
    line_no: usize,
    radius: f64,
    opt: [f64; 2],
    direction_opt: bool,
    result: &mut [f64; 2],
) -> bool {
    const EPS: f64 = 1e-5;
    let line = &lines[line_no];
    let dot_product = dot(line.point, line.direction);
    let discriminant = dot_product * dot_product + radius * radius - dot(line.point, line.point);
    if discriminant < 0.0 {
        return false;
    }
    let sqrt_disc = discriminant.sqrt();
    let mut t_left = -dot_product - sqrt_disc;
    let mut t_right = -dot_product + sqrt_disc;
    for i in 0..line_no {
        let denom = det(line.direction, lines[i].direction);
        let numer = det(lines[i].direction, sub(line.point, lines[i].point));
        if denom.abs() <= EPS {
            if numer < 0.0 {
                return false;
            }
            continue;
        }
        let t = numer / denom;
        if denom >= 0.0 {
            t_right = t_right.min(t);
        } else {
            t_left = t_left.max(t);
        }
        if t_left > t_right {
            return false;
        }
    }
    if direction_opt {
        if dot(opt, line.direction) > 0.0 {
            *result = add(line.point, scale(line.direction, t_right));
        } else {
            *result = add(line.point, scale(line.direction, t_left));
        }
    } else {
        let t = dot(line.direction, sub(opt, line.point));
        if t < t_left {
            *result = add(line.point, scale(line.direction, t_left));
        } else if t > t_right {
            *result = add(line.point, scale(line.direction, t_right));
        } else {
            *result = add(line.point, scale(line.direction, t));
        }
    }
    true
}

fn linear_program2(
    lines: &[Line],
    radius: f64,
    opt: [f64; 2],
    direction_opt: bool,
    result: &mut [f64; 2],
) -> usize {
    if direction_opt {
        *result = scale(opt, radius);
    } else if dot(opt, opt) > radius * radius {
        let n = dot(opt, opt).sqrt();
        *result = scale(opt, radius / n);
    } else {
        *result = opt;
    }
    for i in 0..lines.len() {
        if det(lines[i].direction, sub(lines[i].point, *result)) > 0.0 {
            let saved = *result;
            if !linear_program1(lines, i, radius, opt, direction_opt, result) {
                *result = saved;
                return i;
            }
        }
    }
    lines.len()
}

fn linear_program3(
    lines: &[Line],
    num_obst: usize,
    begin: usize,
    radius: f64,
    result: &mut [f64; 2],
) {
    const EPS: f64 = 1e-5;
    let mut distance = 0.0;
    for i in begin..lines.len() {
        if det(lines[i].direction, sub(lines[i].point, *result)) > distance {
            let mut proj = Vec::new();
            proj.extend_from_slice(&lines[..num_obst]);
            for j in num_obst..i {
                let determinant = det(lines[i].direction, lines[j].direction);
                let point = if determinant.abs() <= EPS {
                    if dot(lines[i].direction, lines[j].direction) > 0.0 {
                        continue;
                    }
                    scale(add(lines[i].point, lines[j].point), 0.5)
                } else {
                    add(
                        lines[i].point,
                        scale(
                            lines[i].direction,
                            det(lines[j].direction, sub(lines[i].point, lines[j].point))
                                / determinant,
                        ),
                    )
                };
                let diff = sub(lines[j].direction, lines[i].direction);
                let n = dot(diff, diff).sqrt().max(1e-8);
                proj.push(Line {
                    point,
                    direction: scale(diff, 1.0 / n),
                });
            }
            let saved = *result;
            let opt = [-lines[i].direction[1], lines[i].direction[0]];
            if linear_program2(&proj, radius, opt, true, result) < proj.len() {
                *result = saved;
            }
            distance = det(lines[i].direction, sub(lines[i].point, *result));
        }
    }
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn det(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: [f64; 2], s: f64) -> [f64; 2] {
    [a[0] * s, a[1] * s]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Limits;

    #[test]
    fn head_on_velocities_diverge() {
        let own_a = Ownship {
            id: 1,
            east: 0.0,
            north: 0.0,
            up: 60.0,
            vel_e: 10.0,
            vel_n: 0.0,
            vel_u: 0.0,
            preferred_track: 0.0,
            preferred_speed: 10.0,
            preferred_alt: 60.0,
            route: &[],
            corridor_index: 0,
            travel_sign: 1.0,
        };
        let own_b = Ownship {
            id: 2,
            east: 50.0,
            north: 0.0,
            up: 60.0,
            vel_e: -10.0,
            vel_n: 0.0,
            vel_u: 0.0,
            preferred_track: std::f64::consts::PI,
            preferred_speed: 10.0,
            preferred_alt: 60.0,
            route: &[],
            corridor_index: 0,
            travel_sign: -1.0,
        };
        let traffic_b = Traffic {
            id: 2,
            east: 50.0,
            north: 0.0,
            up: 60.0,
            vel_e: -10.0,
            vel_n: 0.0,
            vel_u: 0.0,
            corridor_index: 0,
            travel_sign: -1.0,
        };
        let traffic_a = Traffic {
            id: 1,
            east: 0.0,
            north: 0.0,
            up: 60.0,
            vel_e: 10.0,
            vel_n: 0.0,
            vel_u: 0.0,
            corridor_index: 0,
            travel_sign: 1.0,
        };
        let limits = Limits {
            max_speed: 16.0,
            ..Limits::default()
        };
        let constraints = Constraints {
            corridors: &[],
            limits: &limits,
        };
        let orca = Orca {
            time_horizon_s: 5.0,
            radius_m: 10.0,
            dt_s: 0.5,
        };
        let a = orca.resolve(&own_a, &[traffic_b], &constraints);
        let b = orca.resolve(&own_b, &[traffic_a], &constraints);
        let va = [
            a.ground_speed_mps * a.track_rad.cos(),
            a.ground_speed_mps * a.track_rad.sin(),
        ];
        let vb = [
            b.ground_speed_mps * b.track_rad.cos(),
            b.ground_speed_mps * b.track_rad.sin(),
        ];
        assert!(
            va[1] * vb[1] < 0.0,
            "lateral components should oppose: {:?} {:?}",
            va,
            vb
        );
        assert!(va[1].abs() > 0.2 && vb[1].abs() > 0.2, "{va:?} {vb:?}");
    }
}
