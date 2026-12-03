use daa_eval::daa::DaaMethod;
use daa_eval::types::{Constraints, Maneuver, Ownship, Traffic};
use daa_eval::{run, saturated_corridor, CorridorRules, GeometricWellClear, Orca, FAST_PATH};

struct Blind;

impl DaaMethod for Blind {
    fn name(&self) -> &'static str {
        "blind"
    }
    fn parameters(&self) -> String {
        "track the route, no resolution".into()
    }
    fn resolve(&self, own: &Ownship, _traffic: &[Traffic], constraints: &Constraints) -> Maneuver {
        let vs = ((own.preferred_alt - own.up) * 0.5)
            .clamp(-constraints.limits.max_climb, constraints.limits.max_climb);
        Maneuver::track(own.preferred_track, own.preferred_speed, vs)
    }
}

#[test]
fn blind_traffic_loses_separation() {
    let scene = saturated_corridor();
    let metrics = run(&Blind, &scene);
    assert!(
        metrics.los_pairs > 0,
        "the corridor is saturated only if unprotected traffic loses separation, got {}",
        metrics.los_pairs
    );
}

#[test]
fn three_methods_share_the_scene() {
    let scene = saturated_corridor();
    let methods: Vec<Box<dyn DaaMethod>> = vec![
        Box::new(GeometricWellClear::default()),
        Box::new(Orca {
            dt_s: scene.dt,
            ..Orca::default()
        }),
        Box::new(CorridorRules::default()),
    ];
    assert_eq!(FAST_PATH, "cpu");
    for method in &methods {
        let metrics = run(method.as_ref(), &scene);
        assert_eq!(metrics.aircraft, 18);
        assert!(metrics.mean_deviation_m.is_finite());
        assert!(metrics.mean_delay_s.is_finite());
        assert!(metrics.wall_ms >= 0.0);
    }
}
