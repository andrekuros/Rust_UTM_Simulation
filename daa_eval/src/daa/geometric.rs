use crate::daa::DaaMethod;
use crate::geom::{altitude_rate, horizontal_cpa, vertical_at, wrap_pi};
use crate::types::{Constraints, Maneuver, Ownship, Traffic};

/// Well-clear cylinder and a heading search.
///
/// Intruders are assumed to hold their current velocity. On a tie the search
/// prefers a right turn (negative track delta).
pub struct GeometricWellClear {
    pub lookahead_s: f64,
    pub well_clear_h_m: f64,
    pub well_clear_v_m: f64,
}

impl Default for GeometricWellClear {
    fn default() -> Self {
        Self {
            lookahead_s: 8.0,
            well_clear_h_m: 50.0,
            well_clear_v_m: 15.0,
        }
    }
}

impl DaaMethod for GeometricWellClear {
    fn name(&self) -> &'static str {
        "geometric"
    }

    fn parameters(&self) -> String {
        format!(
            "lookahead {:.0} s, well-clear {:.0} m horizontal / {:.0} m vertical, heading search ±90°",
            self.lookahead_s, self.well_clear_h_m, self.well_clear_v_m
        )
    }

    fn resolve(&self, own: &Ownship, traffic: &[Traffic], constraints: &Constraints) -> Maneuver {
        let speed = own.preferred_speed;
        let vs = altitude_rate(own.up, own.preferred_alt, constraints.limits.max_climb);
        let follow = Maneuver::track(own.preferred_track, speed, vs);
        let conflicts: Vec<&Traffic> = traffic
            .iter()
            .filter(|t| self.in_conflict(own, t))
            .collect();
        if conflicts.is_empty() {
            return follow;
        }

        let mut best_track = own.preferred_track;
        let mut best_score = f64::NEG_INFINITY;
        let mut best_miss = 0.0;
        let mut any = false;
        for k in -6i32..=6 {
            let track = wrap_pi(own.preferred_track + (k as f64) * 15.0_f64.to_radians());
            if !self.stays_in_corridor(own, track, speed, constraints) {
                continue;
            }
            any = true;
            let miss = self.min_miss(own, track, speed, &conflicts);
            // Smaller turns win ties. A right turn (k < 0) wins a symmetric tie.
            let score = miss - 0.25 * (k.abs() as f64) + if k < 0 { 0.4 } else { 0.0 };
            if score > best_score {
                best_score = score;
                best_miss = miss;
                best_track = track;
            }
        }

        if !any || best_miss < self.well_clear_h_m {
            let vertical = self.vertical_away(own, &conflicts, constraints.limits.max_climb);
            return Maneuver::track(own.preferred_track, speed, vertical);
        }
        Maneuver::track(best_track, speed, 0.0)
    }
}

impl GeometricWellClear {
    fn in_conflict(&self, own: &Ownship, t: &Traffic) -> bool {
        let (tau, h) = horizontal_cpa(
            [own.east, own.north],
            [own.vel_e, own.vel_n],
            [t.east, t.north],
            [t.vel_e, t.vel_n],
        );
        if tau > self.lookahead_s {
            return false;
        }
        let v = vertical_at(own.up, own.vel_u, t.up, t.vel_u, tau);
        h < self.well_clear_h_m && v < self.well_clear_v_m
    }

    fn min_miss(&self, own: &Ownship, track: f64, speed: f64, conflicts: &[&Traffic]) -> f64 {
        let v = [speed * track.cos(), speed * track.sin()];
        let mut miss = f64::MAX;
        for t in conflicts {
            let (_tau, h) = horizontal_cpa(
                [own.east, own.north],
                v,
                [t.east, t.north],
                [t.vel_e, t.vel_n],
            );
            miss = miss.min(h);
        }
        miss
    }

    fn stays_in_corridor(
        &self,
        own: &Ownship,
        track: f64,
        speed: f64,
        constraints: &Constraints,
    ) -> bool {
        let Some(c) = constraints.corridors.get(own.corridor_index) else {
            return true;
        };
        let horizon = 3.0;
        let east = own.east + speed * track.cos() * horizon;
        let north = own.north + speed * track.sin() * horizon;
        let (_s, left) = c.frame(east, north);
        left.abs() <= c.half_width_m - 2.0
    }

    fn vertical_away(&self, own: &Ownship, conflicts: &[&Traffic], max_climb: f64) -> f64 {
        let Some(t) = conflicts.iter().min_by(|a, b| {
            let da = (a.east - own.east).hypot(a.north - own.north);
            let db = (b.east - own.east).hypot(b.north - own.north);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            return 0.0;
        };
        let sign = if (own.up - t.up).abs() < 1.0 {
            if own.id < t.id {
                1.0
            } else {
                -1.0
            }
        } else {
            (own.up - t.up).signum()
        };
        sign * max_climb
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Corridor, Limits};

    fn head_on() -> (Ownship<'static>, Traffic, Corridor) {
        let corridor = Corridor {
            name: "ew".into(),
            origin_e: -500.0,
            origin_n: 0.0,
            origin_u: 60.0,
            axis_e: 1.0,
            axis_n: 0.0,
            length_m: 1000.0,
            half_width_m: 80.0,
            half_height_m: 30.0,
        };
        let own = Ownship {
            id: 1,
            east: 0.0,
            north: 0.0,
            up: 60.0,
            vel_e: 12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            preferred_track: 0.0,
            preferred_speed: 12.0,
            preferred_alt: 60.0,
            route: &[[0.0, 0.0, 60.0], [500.0, 0.0, 60.0]],
            corridor_index: 0,
            travel_sign: 1.0,
        };
        let traffic = Traffic {
            id: 2,
            east: 80.0,
            north: 0.0,
            up: 60.0,
            vel_e: -12.0,
            vel_n: 0.0,
            vel_u: 0.0,
            corridor_index: 0,
            travel_sign: -1.0,
        };
        (own, traffic, corridor)
    }

    #[test]
    fn head_on_turns_right() {
        let (own, traffic, corridor) = head_on();
        let limits = Limits::default();
        let constraints = Constraints {
            corridors: std::slice::from_ref(&corridor),
            limits: &limits,
        };
        let m = GeometricWellClear::default().resolve(&own, &[traffic], &constraints);
        let delta = wrap_pi(m.track_rad - own.preferred_track);
        assert!(delta < -10.0_f64.to_radians(), "track delta {delta}");
    }
}
