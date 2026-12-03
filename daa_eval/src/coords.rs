//! WGS84 geodetic coordinates to a local east-north-up frame, and back.
//!
//! The scenario is stored in degrees and meters. [`EnuOrigin::to_enu`] runs
//! once at the start of a run. [`EnuOrigin::to_geodetic`] is for output.

const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;
const E2: f64 = F * (2.0 - F);

#[derive(Clone, Copy, Debug)]
pub struct EnuOrigin {
    sin_lat: f64,
    cos_lat: f64,
    sin_lon: f64,
    cos_lon: f64,
    ecef0: [f64; 3],
}

impl EnuOrigin {
    pub fn new(lat_deg: f64, lon_deg: f64, alt_m: f64) -> Self {
        let lat0 = lat_deg.to_radians();
        let lon0 = lon_deg.to_radians();
        let (sin_lat, cos_lat) = lat0.sin_cos();
        let (sin_lon, cos_lon) = lon0.sin_cos();
        let ecef0 = geodetic_to_ecef(lat0, lon0, alt_m);
        Self {
            sin_lat,
            cos_lat,
            sin_lon,
            cos_lon,
            ecef0,
        }
    }

    pub fn to_enu(&self, lat_deg: f64, lon_deg: f64, alt_m: f64) -> [f64; 3] {
        let ecef = geodetic_to_ecef(lat_deg.to_radians(), lon_deg.to_radians(), alt_m);
        let dx = ecef[0] - self.ecef0[0];
        let dy = ecef[1] - self.ecef0[1];
        let dz = ecef[2] - self.ecef0[2];
        let east = -self.sin_lon * dx + self.cos_lon * dy;
        let north = -self.sin_lat * self.cos_lon * dx - self.sin_lat * self.sin_lon * dy
            + self.cos_lat * dz;
        let up =
            self.cos_lat * self.cos_lon * dx + self.cos_lat * self.sin_lon * dy + self.sin_lat * dz;
        [east, north, up]
    }

    pub fn to_geodetic(&self, east: f64, north: f64, up: f64) -> (f64, f64, f64) {
        let dx = -self.sin_lon * east - self.sin_lat * self.cos_lon * north
            + self.cos_lat * self.cos_lon * up;
        let dy = self.cos_lon * east - self.sin_lat * self.sin_lon * north
            + self.cos_lat * self.sin_lon * up;
        let dz = self.cos_lat * north + self.sin_lat * up;
        let ecef = [self.ecef0[0] + dx, self.ecef0[1] + dy, self.ecef0[2] + dz];
        let (lat, lon, alt) = ecef_to_geodetic(ecef[0], ecef[1], ecef[2]);
        (lat.to_degrees(), lon.to_degrees(), alt)
    }
}

fn geodetic_to_ecef(lat: f64, lon: f64, alt: f64) -> [f64; 3] {
    let (sin_lat, cos_lat) = lat.sin_cos();
    let (sin_lon, cos_lon) = lon.sin_cos();
    let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt();
    let x = (n + alt) * cos_lat * cos_lon;
    let y = (n + alt) * cos_lat * sin_lon;
    let z = (n * (1.0 - E2) + alt) * sin_lat;
    [x, y, z]
}

fn ecef_to_geodetic(x: f64, y: f64, z: f64) -> (f64, f64, f64) {
    let lon = y.atan2(x);
    let p = x.hypot(y);
    let mut lat = z.atan2(p * (1.0 - E2));
    for _ in 0..8 {
        let sin_lat = lat.sin();
        let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt();
        lat = (z + E2 * n * sin_lat).atan2(p);
    }
    let sin_lat = lat.sin();
    let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt();
    let alt = if lat.cos().abs() > 1e-8 {
        p / lat.cos() - n
    } else {
        z.abs() / sin_lat.abs() - n * (1.0 - E2)
    };
    (lat, lon, alt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_roundtrip_is_zero() {
        let origin = EnuOrigin::new(-23.21, -45.86, 0.0);
        let enu = origin.to_enu(-23.21, -45.86, 60.0);
        assert!(enu[0].abs() < 1e-6);
        assert!(enu[1].abs() < 1e-6);
        assert!((enu[2] - 60.0).abs() < 1e-4);
        let (lat, lon, alt) = origin.to_geodetic(0.0, 0.0, 60.0);
        assert!((lat + 23.21).abs() < 1e-10);
        assert!((lon + 45.86).abs() < 1e-10);
        assert!((alt - 60.0).abs() < 1e-4);
    }

    #[test]
    fn one_kilometer_east_roundtrip() {
        let origin = EnuOrigin::new(-23.21, -45.86, 0.0);
        let (lat, lon, alt) = origin.to_geodetic(1000.0, -250.0, 80.0);
        let enu = origin.to_enu(lat, lon, alt);
        assert!((enu[0] - 1000.0).abs() < 1e-3, "east {}", enu[0]);
        assert!((enu[1] + 250.0).abs() < 1e-3, "north {}", enu[1]);
        assert!((enu[2] - 80.0).abs() < 1e-3, "up {}", enu[2]);
        assert!(lon > -45.86);
        assert!(lat < -23.21);
    }
}
