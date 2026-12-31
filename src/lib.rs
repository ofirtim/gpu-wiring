#![forbid(unsafe_code)]
pub mod availability;
pub mod compare;
pub mod controls;
pub mod diagnose;
pub mod engine;
pub mod history;
pub mod html;
pub mod model;
pub mod output;
pub mod research;
pub mod scan;
pub mod session;
pub mod switches;

pub fn capture(root: &std::path::Path) -> model::Snapshot {
    capture_with_amplifier(root, None)
}

pub fn capture_with_amplifier(root: &std::path::Path, amplifier: Option<&str>) -> model::Snapshot {
    let mut s = scan::scan(root);
    controls::collect(root, &mut s);
    if let Some(value) = amplifier {
        s.controls.push(model::Control {
            source: "owner".into(),
            name: "amplifier".into(),
            value: value.into(),
            choices: vec![],
        });
    }
    research::assess(&mut s);
    diagnose::diagnose(&mut s);
    s
}
