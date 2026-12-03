//! Step loop. DAA methods propose a maneuver; [`crate::kernel::CpuKernel`]
//! applies the shared limits and scores losses of separation.

use std::collections::HashSet;
use std::time::Instant;

use crate::coords::EnuOrigin;
use crate::daa::DaaMethod;
use crate::geom::{route_lookahead, track_to};
use crate::kernel::{CpuKernel, StepKernel, FAST_PATH};
use crate::scenario::GeoScenario;
use crate::types::{
    CommandBuffers, Constraints, Corridor, CraftBuffers, KernelParams, Limits, Maneuver, Ownship,
    Traffic,
};

#[derive(Clone, Debug)]
pub struct RunMetrics {
    pub method: String,
    pub parameters: String,
    pub los_pairs: u32,
    pub mean_deviation_m: f64,
    pub mean_delay_s: f64,
    pub wall_ms: f64,
    pub aircraft: usize,
    pub steps: u32,
}

struct World {
    corridors: Vec<Corridor>,
    craft: CraftBuffers,
    cmd: CommandBuffers,
    ids: Vec<u32>,
    routes: Vec<Vec<[f64; 3]>>,
    corridor_index: Vec<usize>,
    travel_sign: Vec<f64>,
    exit_s: Vec<f64>,
    preferred_speed: Vec<f64>,
    preferred_alt: Vec<f64>,
    nominal_time: Vec<f64>,
    dev_sum: Vec<f64>,
    dev_n: Vec<u32>,
    exit_time: Vec<Option<f64>>,
    limits: Limits,
    neighbor_radius: f64,
    duration: f64,
    params: KernelParams,
}

impl World {
    fn from_geo(scene: &GeoScenario) -> Self {
        let origin = EnuOrigin::new(
            scene.origin.lat_deg,
            scene.origin.lon_deg,
            scene.origin.alt_m,
        );
        let mut corridors = Vec::with_capacity(scene.corridors.len());
        for c in &scene.corridors {
            let a = origin.to_enu(c.start.lat_deg, c.start.lon_deg, c.start.alt_m);
            let b = origin.to_enu(c.end.lat_deg, c.end.lon_deg, c.end.alt_m);
            let de = b[0] - a[0];
            let dn = b[1] - a[1];
            let length = de.hypot(dn).max(1.0);
            corridors.push(Corridor {
                name: c.name.clone(),
                origin_e: a[0],
                origin_n: a[1],
                origin_u: a[2],
                axis_e: de / length,
                axis_n: dn / length,
                length_m: length,
                half_width_m: c.half_width_m,
                half_height_m: c.half_height_m,
            });
        }

        let n = scene.aircraft.len();
        let mut world = Self {
            corridors,
            craft: CraftBuffers {
                east: vec![0.0; n],
                north: vec![0.0; n],
                up: vec![0.0; n],
                vel_e: vec![0.0; n],
                vel_n: vec![0.0; n],
                vel_u: vec![0.0; n],
                active: vec![1; n],
            },
            cmd: CommandBuffers {
                track: vec![0.0; n],
                speed: vec![0.0; n],
                vertical: vec![0.0; n],
            },
            ids: Vec::with_capacity(n),
            routes: Vec::with_capacity(n),
            corridor_index: Vec::with_capacity(n),
            travel_sign: Vec::with_capacity(n),
            exit_s: Vec::with_capacity(n),
            preferred_speed: Vec::with_capacity(n),
            preferred_alt: Vec::with_capacity(n),
            nominal_time: Vec::with_capacity(n),
            dev_sum: vec![0.0; n],
            dev_n: vec![0; n],
            exit_time: vec![None; n],
            limits: scene.limits,
            neighbor_radius: scene.neighbor_radius_m,
            duration: scene.duration_s,
            params: KernelParams {
                dt: scene.dt,
                min_speed: scene.limits.min_speed,
                max_speed: scene.limits.max_speed,
                max_climb: scene.limits.max_climb,
                max_turn_rate: scene.limits.max_turn_rate,
                max_accel: scene.limits.max_accel,
                los_h: scene.los_h_m,
                los_v: scene.los_v_m,
            },
        };

        for (i, a) in scene.aircraft.iter().enumerate() {
            let p = origin.to_enu(a.lat_deg, a.lon_deg, a.alt_m);
            world.craft.east[i] = p[0];
            world.craft.north[i] = p[1];
            world.craft.up[i] = p[2];
            world.craft.vel_e[i] = a.speed_mps * a.track_rad.cos();
            world.craft.vel_n[i] = a.speed_mps * a.track_rad.sin();
            world.ids.push(a.id);
            let route: Vec<[f64; 3]> = a
                .route
                .iter()
                .map(|g| origin.to_enu(g.lat_deg, g.lon_deg, g.alt_m))
                .collect();
            let corridor = &world.corridors[a.corridor];
            let (s, _) = corridor.frame(p[0], p[1]);
            let (exit_s, travel_sign, distance) = if a.exit_at_start {
                (0.0, -1.0, s)
            } else {
                (corridor.length_m, 1.0, corridor.length_m - s)
            };
            world
                .nominal_time
                .push(distance / a.preferred_speed_mps.max(0.5));
            world.exit_s.push(exit_s);
            world.travel_sign.push(travel_sign);
            world.preferred_speed.push(a.preferred_speed_mps);
            world
                .preferred_alt
                .push(route.first().map(|r| r[2]).unwrap_or(p[2]));
            world.corridor_index.push(a.corridor);
            world.routes.push(route);
        }
        world
    }

    fn command(&mut self, method: &dyn DaaMethod) {
        let traffic = self.snapshot();
        let r2 = self.neighbor_radius * self.neighbor_radius;
        let n = self.ids.len();
        for i in 0..n {
            let maneuver = if self.craft.active[i] == 0 {
                Maneuver::track(0.0, 0.0, 0.0)
            } else {
                let target = route_lookahead(
                    self.craft.east[i],
                    self.craft.north[i],
                    &self.routes[i],
                    60.0,
                );
                let preferred_track = track_to(self.craft.east[i], self.craft.north[i], target);
                let own = Ownship {
                    id: self.ids[i],
                    east: self.craft.east[i],
                    north: self.craft.north[i],
                    up: self.craft.up[i],
                    vel_e: self.craft.vel_e[i],
                    vel_n: self.craft.vel_n[i],
                    vel_u: self.craft.vel_u[i],
                    preferred_track,
                    preferred_speed: self.preferred_speed[i],
                    preferred_alt: self.preferred_alt[i],
                    route: &self.routes[i],
                    corridor_index: self.corridor_index[i],
                    travel_sign: self.travel_sign[i],
                };
                let mut nearby = Vec::new();
                for (j, t) in traffic.iter().enumerate() {
                    if i == j || self.craft.active[j] == 0 {
                        continue;
                    }
                    let de = t.east - own.east;
                    let dn = t.north - own.north;
                    if de * de + dn * dn <= r2 {
                        nearby.push(*t);
                    }
                }
                let constraints = Constraints {
                    corridors: &self.corridors,
                    limits: &self.limits,
                };
                method.resolve(&own, &nearby, &constraints)
            };
            self.cmd.track[i] = maneuver.track_rad;
            self.cmd.speed[i] = maneuver.ground_speed_mps;
            self.cmd.vertical[i] = maneuver.vertical_mps;
        }
    }

    fn snapshot(&self) -> Vec<Traffic> {
        (0..self.ids.len())
            .map(|i| Traffic {
                id: self.ids[i],
                east: self.craft.east[i],
                north: self.craft.north[i],
                up: self.craft.up[i],
                vel_e: self.craft.vel_e[i],
                vel_n: self.craft.vel_n[i],
                vel_u: self.craft.vel_u[i],
                corridor_index: self.corridor_index[i],
                travel_sign: self.travel_sign[i],
            })
            .collect()
    }

    fn accumulate(&mut self, t: f64) {
        for i in 0..self.ids.len() {
            if self.craft.active[i] == 0 {
                continue;
            }
            let c = &self.corridors[self.corridor_index[i]];
            self.dev_sum[i] +=
                c.deviation(self.craft.east[i], self.craft.north[i], self.craft.up[i]);
            self.dev_n[i] += 1;
            let (s, _) = c.frame(self.craft.east[i], self.craft.north[i]);
            if self.travel_sign[i] * (s - self.exit_s[i]) >= 0.0 {
                self.exit_time[i] = Some(t);
                self.craft.active[i] = 0;
                self.craft.vel_e[i] = 0.0;
                self.craft.vel_n[i] = 0.0;
                self.craft.vel_u[i] = 0.0;
            }
        }
    }

    fn metrics(
        &self,
        method: &dyn DaaMethod,
        los_pairs: u32,
        wall_ms: f64,
        steps: u32,
    ) -> RunMetrics {
        let n = self.ids.len();
        let mut deviation = 0.0;
        let mut delay = 0.0;
        for i in 0..n {
            let samples = self.dev_n[i].max(1) as f64;
            deviation += self.dev_sum[i] / samples;
            let te = self.exit_time[i].unwrap_or(self.duration);
            delay += te - self.nominal_time[i];
        }
        let n_f = n.max(1) as f64;
        RunMetrics {
            method: method.name().to_string(),
            parameters: method.parameters(),
            los_pairs,
            mean_deviation_m: deviation / n_f,
            mean_delay_s: delay / n_f,
            wall_ms,
            aircraft: n,
            steps,
        }
    }
}

pub fn run(method: &dyn DaaMethod, scene: &GeoScenario) -> RunMetrics {
    let mut world = World::from_geo(scene);
    let mut kernel = CpuKernel::default();
    let mut los: HashSet<(u32, u32)> = HashSet::new();
    let steps = (scene.duration_s / scene.dt).round() as u32;
    let started = Instant::now();
    let mut t = 0.0;
    for _ in 0..steps {
        world.command(method);
        let pairs = kernel
            .step(&mut world.craft, &world.cmd, &world.params)
            .to_vec();
        for (i, j) in pairs {
            let a = world.ids[i as usize];
            let b = world.ids[j as usize];
            los.insert((a.min(b), a.max(b)));
        }
        t += scene.dt;
        world.accumulate(t);
    }
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    world.metrics(method, los.len() as u32, wall_ms, steps)
}

pub fn format_report(rows: &[RunMetrics], scene: &GeoScenario) -> String {
    let mut out = String::new();
    out.push_str("# DAA bake-off — saturated corridor\n\n");
    out.push_str(&format!(
        "Origin (lat, lon, alt): {:.6}, {:.6}, {:.1} m. São José dos Campos, inside the existing geofence.\n\n",
        scene.origin.lat_deg, scene.origin.lon_deg, scene.origin.alt_m
    ));
    out.push_str(
        "Corridor gates, stored as lat/lon and converted once into ENU for the step loop:\n\n",
    );
    for c in &scene.corridors {
        out.push_str(&format!(
            "- {} — start {:.6}, {:.6}, {:.1} m; end {:.6}, {:.6}, {:.1} m; half-width {:.0} m\n",
            c.name,
            c.start.lat_deg,
            c.start.lon_deg,
            c.start.alt_m,
            c.end.lat_deg,
            c.end.lon_deg,
            c.end.alt_m,
            c.half_width_m
        ));
    }
    out.push_str(&format!(
        "\nLoss of separation: unique pairs closer than {:.0} m horizontally and {:.0} m vertically at the same time.\n",
        scene.los_h_m, scene.los_v_m
    ));
    out.push_str(
        "Deviation: mean distance to the assigned centerline, meters, averaged across aircraft.\n",
    );
    out.push_str("Time: mean extra seconds to the exit gate against cruise speed on that route.\n");
    out.push_str(&format!(
        "Fast path: {FAST_PATH} kernel. Shared limits: speed {:.0}–{:.0} m/s, accel {:.0} m/s², turn {:.0}°/s, climb {:.0} m/s. dt {:.1} s, duration {:.0} s, {} aircraft.\n\n",
        scene.limits.min_speed,
        scene.limits.max_speed,
        scene.limits.max_accel,
        scene.limits.max_turn_rate.to_degrees(),
        scene.limits.max_climb,
        scene.dt,
        scene.duration_s,
        scene.aircraft.len()
    ));
    out.push_str("| method | los_pairs | mean_deviation_m | mean_delay_s | wall_ms |\n");
    out.push_str("| --- | ---: | ---: | ---: | ---: |\n");
    for row in rows {
        out.push_str(&format!(
            "| {} | {} | {:.2} | {:.2} | {:.1} |\n",
            row.method, row.los_pairs, row.mean_deviation_m, row.mean_delay_s, row.wall_ms
        ));
    }
    out.push_str("\nTriggers, not used as the score:\n\n");
    for row in rows {
        out.push_str(&format!("- `{}`: {}\n", row.method, row.parameters));
    }
    out.push('\n');
    out
}
