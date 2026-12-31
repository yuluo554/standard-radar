//! In-process benchmark driver used by `harness/bench_harness.py`.
//!
//! * `--mode inproc --n N --argv '<json array>'`: call `standard_radar::run` N times
//!   with a byte sink (no process creation; the twin of Python main(argv)).
//! * `--mode pure --n N --input <spec>`: pure-compute workload, inputs built/loaded once:
//!     - `<int>` (e.g. 1000 / 10000 / 50000): diff_entries on generated entry maps
//!       (same generator as the Python side, changed = n // 10)
//!     - `compute_benchmark`: benchmark::compute_benchmark(None, None)
//!
//! Prints one JSON line: {"mode":...,"n":...,"median_ms":...,"min_ms":...,"p90_ms":...}

use organ_core::json;
use standard_radar::diffing::{diff_entries_sorted, MissingTracker};
use standard_radar::models::StandardEntry;
use std::hint::black_box;
use std::time::Instant;

fn stats(mut xs: Vec<f64>) -> (f64, f64, f64) {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = xs.len();
    let median = if n % 2 == 1 {
        xs[n / 2]
    } else {
        (xs[n / 2 - 1] + xs[n / 2]) / 2.0
    };
    let p90 = xs[((n as f64) * 0.9) as usize];
    (median, xs[0], p90)
}

fn make_entries(n: usize, prefix: &str, changed: usize) -> Vec<StandardEntry> {
    let mut vec: Vec<StandardEntry> = Vec::with_capacity(n);
    for i in 0..n {
        let std_id = format!("{}-{}", prefix, i);
        let mut e = StandardEntry::new(
            &std_id,
            "GB",
            &format!("GB/T {}-2026", 10000 + i),
            &format!("标准{}", i),
        );
        e.set_nature(Some("推荐性"));
        e.set_issue_date(Some("2026-01-01"));
        e.set_act_date(Some("2026-12-01"));
        e.set_state(Some(if i < changed {
            "现行"
        } else {
            "即将实施"
        }));
        e.set_dept(Some("标准委"));
        vec.push(e);
    }
    vec.sort_by(|a, b| a.std_id().cmp(b.std_id()));
    vec
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = String::new();
    let mut n: usize = 40;
    let mut argv_json: Option<String> = None;
    let mut input: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" => {
                i += 1;
                mode = args[i].clone();
            }
            "--n" => {
                i += 1;
                n = args[i].parse().expect("--n must be an integer");
            }
            "--argv" => {
                i += 1;
                argv_json = Some(args[i].clone());
            }
            "--input" => {
                i += 1;
                input = Some(args[i].clone());
            }
            "--basis" => {
                i += 1;
                // not used by standard-radar pure workloads
            }
            other => panic!("unknown argument {other}"),
        }
        i += 1;
    }
    let mut times: Vec<f64> = Vec::with_capacity(n);
    match mode.as_str() {
        "inproc" => {
            let parsed =
                json::parse(argv_json.as_deref().expect("--argv required")).expect("argv json");
            let argv: Vec<String> = parsed
                .as_array()
                .expect("argv must be an array")
                .iter()
                .map(organ_core::json::py_str)
                .collect();
            for _ in 0..2 {
                let mut sink = Vec::with_capacity(8192);
                let _ = standard_radar::run(&argv, &mut sink);
            }
            for _ in 0..n {
                let mut sink = Vec::with_capacity(8192);
                let t0 = Instant::now();
                let code = standard_radar::run(&argv, &mut sink);
                let dt = t0.elapsed().as_secs_f64() * 1000.0;
                black_box(code);
                black_box(sink.len());
                times.push(dt);
            }
        }
        "pure" => {
            let spec = input.clone().expect("--input required");
            if spec == "compute_benchmark" {
                for _ in 0..3 {
                    black_box(
                        standard_radar::benchmark::compute_benchmark(None, None)
                            .expect("benchmark"),
                    );
                }
                for _ in 0..n {
                    let t0 = Instant::now();
                    let res = standard_radar::benchmark::compute_benchmark(None, None)
                        .expect("benchmark");
                    let dt = t0.elapsed().as_secs_f64() * 1000.0;
                    black_box(res);
                    times.push(dt);
                }
            } else {
                let count: usize = spec
                    .parse()
                    .expect("--input must be entry count or compute_benchmark");
                let prev = make_entries(count, "s", 0);
                let curr = make_entries(count, "s", count / 10);
                for _ in 0..5 {
                    let mut tracker = MissingTracker::new();
                    black_box(diff_entries_sorted(
                        &prev,
                        &curr,
                        Some("R1"),
                        Some("R2"),
                        true,
                        &mut tracker,
                    ));
                }
                for _ in 0..n {
                    let mut tracker = MissingTracker::new();
                    let t0 = Instant::now();
                    let events = diff_entries_sorted(
                        &prev,
                        &curr,
                        Some("R1"),
                        Some("R2"),
                        true,
                        &mut tracker,
                    );
                    let dt = t0.elapsed().as_secs_f64() * 1000.0;
                    black_box(events.len());
                    times.push(dt);
                }
            }
        }
        other => panic!("unknown mode {other}"),
    }
    let (median, min, p90) = stats(times);
    println!(
        "{{\"mode\":\"{}\",\"n\":{},\"median_ms\":{:.4},\"min_ms\":{:.4},\"p90_ms\":{:.4}}}",
        mode, n, median, min, p90
    );
}
