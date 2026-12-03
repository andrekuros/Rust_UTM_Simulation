/// Shared limits applied by the step kernel after every method's maneuver.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub min_speed: f64,
    pub max_speed: f64,
    pub max_climb: f64,
    pub max_turn_rate: f64,
    pub max_accel: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            min_speed: 0.0,
            max_speed: 16.0,
            max_climb: 3.0,
            max_turn_rate: 40.0_f64.to_radians(),
            max_accel: 4.0,
        }
    }
}

/// Level corridor centerline in the local ENU frame.
#[derive(Clone, Debug)]
pub struct Corridor {
    pub name: String,
    pub origin_e: f64,
    pub origin_n: f64,
    pub origin_u: f64,
    pub axis_e: f64,
    pub axis_n: f64,
    pub length_m: f64,
    pub half_width_m: f64,
    pub half_height_m: f64,
}

impl Corridor {
    /// Along-track meters from `origin`, and signed left-of-axis meters.
    pub fn frame(&self, east: f64, north: f64) -> (f64, f64) {
        let de = east - self.origin_e;
        let dn = north - self.origin_n;
        let s = de * self.axis_e + dn * self.axis_n;
        let left = -de * self.axis_n + dn * self.axis_e;
        (s, left)
    }

    pub fn deviation(&self, east: f64, north: f64, up: f64) -> f64 {
        let (_s, left) = self.frame(east, north);
        let vert = up - self.origin_u;
        left.hypot(vert)
    }
}

/// Ownship view passed to every DAA method. Positions are ENU meters.
pub struct Ownship<'a> {
    pub id: u32,
    pub east: f64,
    pub north: f64,
    pub up: f64,
    pub vel_e: f64,
    pub vel_n: f64,
    pub vel_u: f64,
    pub preferred_track: f64,
    pub preferred_speed: f64,
    pub preferred_alt: f64,
    pub route: &'a [[f64; 3]],
    pub corridor_index: usize,
    /// +1 flies toward increasing along-track, -1 toward the origin.
    pub travel_sign: f64,
}

/// Intruder state. Same frame and units as [`Ownship`].
#[derive(Clone, Copy, Debug)]
pub struct Traffic {
    pub id: u32,
    pub east: f64,
    pub north: f64,
    pub up: f64,
    pub vel_e: f64,
    pub vel_n: f64,
    pub vel_u: f64,
    pub corridor_index: usize,
    pub travel_sign: f64,
}

/// Corridor geometry and the performance limits every method must live inside.
pub struct Constraints<'a> {
    pub corridors: &'a [Corridor],
    pub limits: &'a Limits,
}

/// Resolution maneuver. The kernel turns, accelerates, and climbs toward it.
#[derive(Clone, Copy, Debug)]
pub struct Maneuver {
    pub track_rad: f64,
    pub ground_speed_mps: f64,
    pub vertical_mps: f64,
}

impl Maneuver {
    pub fn track(track_rad: f64, ground_speed_mps: f64, vertical_mps: f64) -> Self {
        Self {
            track_rad,
            ground_speed_mps,
            vertical_mps,
        }
    }
}

/// SoA state the step kernel reads and writes. This is the buffer a GPU
/// kernel would launch on.
#[derive(Clone, Debug)]
pub struct CraftBuffers {
    pub east: Vec<f64>,
    pub north: Vec<f64>,
    pub up: Vec<f64>,
    pub vel_e: Vec<f64>,
    pub vel_n: Vec<f64>,
    pub vel_u: Vec<f64>,
    pub active: Vec<u8>,
}

impl CraftBuffers {
    pub fn len(&self) -> usize {
        self.east.len()
    }
}

#[derive(Clone, Debug)]
pub struct CommandBuffers {
    pub track: Vec<f64>,
    pub speed: Vec<f64>,
    pub vertical: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct KernelParams {
    pub dt: f64,
    pub min_speed: f64,
    pub max_speed: f64,
    pub max_climb: f64,
    pub max_turn_rate: f64,
    pub max_accel: f64,
    pub los_h: f64,
    pub los_v: f64,
}
