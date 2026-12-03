//! Saturated two-corridor scene inside the São José dos Campos geofence
//! used by the existing xTM scenes.
//!
//! Traffic is built in meters, then stored as lat/lon/altitude. The step
//! loop converts those coordinates once.

use crate::coords::EnuOrigin;
use crate::types::Limits;

/// The geofence of `xTM_refs/testeprimordial*.py`.
pub const SJC_LAT_MIN: f64 = -23.2800;
pub const SJC_LAT_MAX: f64 = -23.1300;
pub const SJC_LON_MIN: f64 = -45.9700;
pub const SJC_LON_MAX: f64 = -45.7500;

#[derive(Clone, Copy, Debug)]
pub struct GeoPoint {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_m: f64,
}

#[derive(Clone, Debug)]
pub struct GeoCorridor {
    pub name: String,
    pub start: GeoPoint,
    pub end: GeoPoint,
    pub half_width_m: f64,
    pub half_height_m: f64,
}

#[derive(Clone, Debug)]
pub struct GeoAircraft {
    pub id: u32,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub alt_m: f64,
    pub track_rad: f64,
    pub speed_mps: f64,
    pub preferred_speed_mps: f64,
    pub route: Vec<GeoPoint>,
    pub corridor: usize,
    /// Leave at the corridor origin instead of the far gate.
    pub exit_at_start: bool,
}

#[derive(Clone, Debug)]
pub struct GeoScenario {
    pub origin: GeoPoint,
    pub corridors: Vec<GeoCorridor>,
    pub aircraft: Vec<GeoAircraft>,
    pub dt: f64,
    pub duration_s: f64,
    pub limits: Limits,
    pub los_h_m: f64,
    pub los_v_m: f64,
    pub neighbor_radius_m: f64,
}

/// East-west and north-south corridors crossing at 60 m, inside the SJC fence.
/// Opposite flows share one altitude, and a faster aircraft sits behind a
/// slower one on each stream.
pub fn saturated_corridor() -> GeoScenario {
    let origin = GeoPoint {
        lat_deg: -23.2100,
        lon_deg: -45.8600,
        alt_m: 0.0,
    };
    let frame = EnuOrigin::new(origin.lat_deg, origin.lon_deg, origin.alt_m);
    let alt = 60.0;
    let half = 700.0;
    let to = |e: f64, n: f64| -> GeoPoint {
        let (lat, lon, up) = frame.to_geodetic(e, n, alt);
        GeoPoint {
            lat_deg: lat,
            lon_deg: lon,
            alt_m: up,
        }
    };
    let ew = GeoCorridor {
        name: "east-west".into(),
        start: to(-half, 0.0),
        end: to(half, 0.0),
        half_width_m: 30.0,
        half_height_m: 20.0,
    };
    let ns = GeoCorridor {
        name: "north-south".into(),
        start: to(0.0, -half),
        end: to(0.0, half),
        half_width_m: 30.0,
        half_height_m: 20.0,
    };

    let mut aircraft = Vec::new();
    let mut id = 0u32;
    let push = |aircraft: &mut Vec<GeoAircraft>,
                id: &mut u32,
                e: f64,
                n: f64,
                track: f64,
                speed: f64,
                gate: GeoPoint,
                corridor: usize,
                exit_at_start: bool| {
        let here = to(e, n);
        aircraft.push(GeoAircraft {
            id: *id,
            lat_deg: here.lat_deg,
            lon_deg: here.lon_deg,
            alt_m: here.alt_m,
            track_rad: track,
            speed_mps: speed,
            preferred_speed_mps: speed,
            route: vec![here, gate],
            corridor,
            exit_at_start,
        });
        *id += 1;
    };

    // Eastbound. A 15 m/s aircraft sits 70 m behind a 10 m/s leader.
    let east_gate = to(half, 0.0);
    for (e, speed) in [
        (-520.0, 15.0),
        (-450.0, 10.0),
        (-300.0, 15.0),
        (-230.0, 10.0),
        (-80.0, 12.0),
    ] {
        push(
            &mut aircraft,
            &mut id,
            e,
            0.0,
            0.0,
            speed,
            east_gate,
            0,
            false,
        );
    }
    // Westbound, mirrored.
    let west_gate = to(-half, 0.0);
    for (e, speed) in [
        (520.0, 15.0),
        (450.0, 10.0),
        (300.0, 15.0),
        (230.0, 10.0),
        (80.0, 12.0),
    ] {
        push(
            &mut aircraft,
            &mut id,
            e,
            0.0,
            std::f64::consts::PI,
            speed,
            west_gate,
            0,
            true,
        );
    }
    let north_gate = to(0.0, half);
    for (n, speed) in [
        (-400.0, 12.0),
        (-300.0, 12.0),
        (-180.0, 14.0),
        (-80.0, 12.0),
    ] {
        push(
            &mut aircraft,
            &mut id,
            0.0,
            n,
            std::f64::consts::FRAC_PI_2,
            speed,
            north_gate,
            1,
            false,
        );
    }
    let south_gate = to(0.0, -half);
    for (n, speed) in [(400.0, 12.0), (300.0, 12.0), (180.0, 14.0), (80.0, 12.0)] {
        push(
            &mut aircraft,
            &mut id,
            0.0,
            n,
            -std::f64::consts::FRAC_PI_2,
            speed,
            south_gate,
            1,
            true,
        );
    }

    GeoScenario {
        origin,
        corridors: vec![ew, ns],
        aircraft,
        dt: 0.5,
        duration_s: 150.0,
        limits: Limits::default(),
        los_h_m: 20.0,
        los_v_m: 10.0,
        neighbor_radius_m: 450.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_lies_inside_the_sjc_geofence() {
        let scene = saturated_corridor();
        assert_eq!(scene.aircraft.len(), 18);
        for a in &scene.aircraft {
            assert!(
                (SJC_LAT_MIN..=SJC_LAT_MAX).contains(&a.lat_deg),
                "lat {}",
                a.lat_deg
            );
            assert!(
                (SJC_LON_MIN..=SJC_LON_MAX).contains(&a.lon_deg),
                "lon {}",
                a.lon_deg
            );
            assert!((a.alt_m - 60.0).abs() < 0.05, "alt {}", a.alt_m);
        }
        for c in &scene.corridors {
            for p in [c.start, c.end] {
                assert!((SJC_LAT_MIN..=SJC_LAT_MAX).contains(&p.lat_deg));
                assert!((SJC_LON_MIN..=SJC_LON_MAX).contains(&p.lon_deg));
            }
        }
    }
}
