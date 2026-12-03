//! Swappable detect-and-avoid methods.
//!
//! Every method sees the same ownship, traffic, and corridor constraints and
//! returns the same [`Maneuver`]. Coordination assumptions differ and are
//! stated on each type.

mod corridor;
mod geometric;
mod orca;

pub use corridor::CorridorRules;
pub use geometric::GeometricWellClear;
pub use orca::Orca;

use crate::types::{Constraints, Maneuver, Ownship, Traffic};

pub trait DaaMethod {
    fn name(&self) -> &'static str;
    /// One line printed with the metrics so the internal trigger is visible.
    fn parameters(&self) -> String;
    fn resolve(&self, own: &Ownship, traffic: &[Traffic], constraints: &Constraints) -> Maneuver;
}
