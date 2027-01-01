//! Manual, opt-in release timings. Output consists only of aggregate counts
//! and durations. Installed program names and commands never enter the CSV.
use crate::{
    inventory::{self, Program},
    model::Catalog,
};
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "local benchmark"]
fn bench_catalog() {
    let mut catalog = Catalog {
        apps: (0..10_000)
            .map(|i| Program {
                name: format!("Project {i:05}"),
                publisher: format!("Publisher {}", i % 25),
                version: format!("{}.0", i % 12),
                ..Default::default()
            })
            .collect(),
        // Keep the original workload of exactly 400 publisher matches.
        // An unquoted 12 can now match a project name in another field.
        search: r#"publisher:"Publisher 12""#.into(),
        ..Default::default()
    };
    for i in -5i32..31 {
        let start = Instant::now();
        let apps = black_box(inventory::list().unwrap());
        let read = start.elapsed().as_micros();
        let start = Instant::now();
        catalog.filter();
        let filter = start.elapsed().as_micros();
        assert_eq!(catalog.rows.len(), 400);
        assert!(
            catalog
                .rows
                .iter()
                .all(|&i| catalog.apps[i].publisher == "Publisher 12")
        );
        if i >= 0 {
            println!("UNLATCH_BENCH,inventory,{i},{read}");
            println!("UNLATCH_BENCH,filter,{i},{filter}");
        }
        if i == 0 {
            println!("Inventory entry count {}", apps.len());
        }
    }
}
