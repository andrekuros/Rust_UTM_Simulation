//! Detect-and-avoid bake-off.
//!
//! Scenarios are lat/lon/altitude. They are converted once into a local
//! east-north-up frame, the step loop runs in meters, and geodetic
//! coordinates are produced only for the written report.
//!
//! ```text
//! cargo run --release --manifest-path daa_eval/Cargo.toml --bin daa-bakeoff
//! ```

pub mod coords;
pub mod daa;
pub mod geom;
pub mod kernel;
pub mod scenario;
pub mod sim;
pub mod types;

pub use daa::{CorridorRules, DaaMethod, GeometricWellClear, Orca};
pub use kernel::FAST_PATH;
pub use scenario::saturated_corridor;
pub use sim::{format_report, run, RunMetrics};
