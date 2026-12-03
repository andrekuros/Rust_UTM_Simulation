use std::fs;
use std::path::PathBuf;

use daa_eval::{
    format_report, run, saturated_corridor, CorridorRules, DaaMethod, GeometricWellClear, Orca,
};

fn main() {
    let scene = saturated_corridor();
    let methods: Vec<Box<dyn DaaMethod>> = vec![
        Box::new(GeometricWellClear::default()),
        Box::new(Orca {
            dt_s: scene.dt,
            ..Orca::default()
        }),
        Box::new(CorridorRules::default()),
    ];
    let rows: Vec<_> = methods.iter().map(|m| run(m.as_ref(), &scene)).collect();
    let report = format_report(&rows, &scene);
    print!("{report}");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/bakeoff.md");
    fs::create_dir_all(path.parent().expect("out directory")).expect("create out");
    fs::write(&path, &report).expect("write metrics");
    eprintln!("wrote {}", path.display());
}
