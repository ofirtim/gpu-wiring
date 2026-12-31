#![forbid(unsafe_code)]
pub mod compare;
pub mod controls;
pub mod diagnose;
pub mod engine;
pub mod html;
pub mod model;
pub mod output;
pub mod scan;

pub fn capture(root: &std::path::Path) -> model::Snapshot {
    let mut s = scan::scan(root);
    controls::collect(root, &mut s);
    research::assess(&mut s);
    diagnose::diagnose(&mut s);
    s
}
pub mod research;
pub mod session;
