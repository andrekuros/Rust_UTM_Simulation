use crate::daa::DaaMethod;
use crate::geom::{altitude_rate, horizontal_cpa, vertical_at, wrap_pi};
use crate::types::{Constraints, Maneuver, Ownship, Traffic};

/// Procedural corridor rules.
///
/// In-trail traffic is separated by speed. Head-on traffic offsets to the
/// right of its own track. Crossing traffic yields when its id is higher.
/// The other aircraft is assumed to follow the same rules.
pub struct CorridorRules {
    pub lookahead_s: f64,
    pub protect_h_m: f64,
    pub protect_v_m: f64,
    pub right_offset_m: f64,
    pub in_trail_gap_m: f64,
    pub yield_speed_mps: f64,
    pub head_on_deg: f64,
    pub in_trail_deg: f64,
}

impl Default for CorridorRules {
    fn default() -> Self {
        Self {
            lookahead_s: 8.0,
            protect_h_m: 35.0,
            protect_v_m: 12.0,
            right_offset_m: 15.0,
            in_trail_gap_m: 45.0,
            yield_speed_mps: 4.0,
            head_on_deg: 150.0,
            in_trail_deg: 30.0,
        }
    }
}

impl DaaMethod for CorridorRules {
    fn name(&self) -> &'static str {
        "corridor"
    }

    fn parameters(&self) -> String {
        format!(
            "in-trail gap {:.0} m, head-on right offset {:.0} m, crossing yield by higher id",
            self.in_trail_gap_m, self.right_offset_m
        )
    }

    fn resolve(&self, own: &Ownship, traffic: &[Traffic], constraints: &Constraints) -> Maneuver {
        let Some(corridor) = constraints.corridors.get(own.corridor_index) else {
            return Maneuver::track(
                own.preferred_track,
                own.preferred_speed,
                altitude_rate(own.up, own.preferred_alt, constraints.limits.max_climb),
            );
        };
        let threats = self.threats(own, traffic);
        let mut offset = 0.0;
        let mut speed = own.preferred_speed;
        let mut vs = altitude_rate(own.up, own.preferred_alt, constraints.limits.max_climb);
        let mut climb_for_head_on = false;
        for t in &threats {
            let angle = t.angle.to_degrees();
            if angle < self.in_trail_deg {
                let range = (t.traffic.east - own.east).hypot(t.traffic.north - own.north);
                if t.ahead && (range < self.in_trail_gap_m || t.h_miss < self.protect_h_m) {
                    let other_spd = t.traffic.vel_e.hypot(t.traffic.vel_n);
                    speed = speed.min((other_spd - 1.0).min(own.preferred_speed));
                }
            } else if angle > self.head_on_deg {
                if corridor.half_width_m < self.right_offset_m + 8.0 {
                    if own.id > t.traffic.id {
                        climb_for_head_on = true;
                    }
                } else {
                    offset = self.right_offset_m;
                }
            } else if own.id > t.traffic.id {
                speed = speed.min(self.yield_speed_mps);
            }
        }
        if climb_for_head_on {
            vs = constraints.limits.max_climb;
            offset = 0.0;
        }
        speed = speed.clamp(constraints.limits.min_speed, constraints.limits.max_speed);
        self.steer(own, constraints, offset, speed, vs)
    }
}

struct Threat<'a> {
    traffic: &'a Traffic,
    angle: f64,
    ahead: bool,
    h_miss: f64,
}

impl CorridorRules {
    fn threats<'a>(&self, own: &Ownship, traffic: &'a [Traffic]) -> Vec<Threat<'a>> {
        let own_track = if own.vel_e.hypot(own.vel_n) > 0.5 {
            own.vel_n.atan2(own.vel_e)
        } else {
            own.preferred_track
        };
        let mut out = Vec::new();
        for t in traffic {
            let other_track = if t.vel_e.hypot(t.vel_n) > 0.5 {
                t.vel_n.atan2(t.vel_e)
            } else {
                0.0
            };
            let angle = wrap_pi(other_track - own_track).abs();
            let (tau, h) = horizontal_cpa(
                [own.east, own.north],
                [own.vel_e, own.vel_n],
                [t.east, t.north],
                [t.vel_e, t.vel_n],
            );
            let v = vertical_at(own.up, own.vel_u, t.up, t.vel_u, tau);
            if tau > self.lookahead_s || h >= self.protect_h_m || v >= self.protect_v_m {
                continue;
            }
            let along = own.travel_sign
                * ((t.east - own.east) * own.vel_e + (t.north - own.north) * own.vel_n);
            let ahead = along > 0.0 || angle > self.head_on_deg.to_radians();
            if angle < self.in_trail_deg.to_radians() && !ahead {
                continue;
            }
            out.push(Threat {
                traffic: t,
                angle,
                ahead,
                h_miss: h,
            });
        }
        out
    }

    fn steer(
        &self,
        own: &Ownship,
        constraints: &Constraints,
        right_offset: f64,
        speed: f64,
        vs: f64,
    ) -> Maneuver {
        let corridor = &constraints.corridors[own.corridor_index];
        let (_s, left) = corridor.frame(own.east, own.north);
        // `left` is left of the corridor axis. Convert to left of the
        // direction of flight, then crab toward a point `right_offset` to the right.
        let travel_left = left * own.travel_sign;
        let error = -right_offset - travel_left;
        let crab = (error / 20.0).atan();
        let axis_track =
            (corridor.axis_n * own.travel_sign).atan2(corridor.axis_e * own.travel_sign);
        Maneuver::track(wrap_pi(axis_track + crab), speed, vs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Corridor, Limits};

    #[test]
    fn head_on_offsets_to_the_right() {
        let corridor = Corridor {
            name: "ew".into(),
            origin_e: -700.0,
            origin_n: 0.0,
            origin_u: 60.0,
            axis_e: 1.0,
            axis_n: 0.0,
            length_m: 1400.0,
            half_width_m: 30.0,
            half_height_m: 20.0,
        };
        let eastbound = Ownship {
            id: 1,
            east: -40.0,
            north: 0.0,
            up: 60.0,
            vel_e: 12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            preferred_track: 0.0,
            preferred_speed: 12.0,
            preferred_alt: 60.0,
            route: &[],
            corridor_index: 0,
            travel_sign: 1.0,
        };
        let west = Traffic {
            id: 2,
            east: 40.0,
            north: 0.0,
            up: 60.0,
            vel_e: -12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            corridor_index: 0,
            travel_sign: -1.0,
        };
        let westbound = Ownship {
            id: 2,
            east: 40.0,
            north: 0.0,
            up: 60.0,
            vel_e: -12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            preferred_track: std::f64::consts::PI,
            preferred_speed: 12.0,
            preferred_alt: 60.0,
            route: &[],
            corridor_index: 0,
            travel_sign: -1.0,
        };
        let east = Traffic {
            id: 1,
            east: -40.0,
            north: 0.0,
            up: 60.0,
            vel_e: 12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            corridor_index: 0,
            travel_sign: 1.0,
        };
        let limits = Limits::default();
        let constraints = Constraints {
            corridors: std::slice::from_ref(&corridor),
            limits: &limits,
        };
        let rules = CorridorRules::default();
        let e = rules.resolve(&eastbound, &[west], &constraints);
        let w = rules.resolve(&westbound, &[east], &constraints);
        assert!(
            e.track_rad < -0.15,
            "eastbound should aim south, track {}",
            e.track_rad
        );
        let wn = w.track_rad.sin();
        assert!(
            wn > 0.1,
            "westbound should aim north, track {}",
            w.track_rad
        );
    }
}
