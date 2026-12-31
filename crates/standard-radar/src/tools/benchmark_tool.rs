//! 真值基准命令行入口（`benchmark` 子命令；等价 legacy tools/benchmark.py）。

use crate::benchmark::compute_benchmark;
use crate::pyfmt::{pad_left, pad_right};
use organ_core::json::JsonValue;

pub fn run(args: &[String], out: &mut String, err: &mut String) -> i32 {
    let mut as_json = false;
    let mut check = false;
    for a in args {
        match a.as_str() {
            "--json" => as_json = true,
            "--check" => check = true,
            "-h" | "--help" => {
                out.push_str("usage: standard-radar benchmark [-h] [--json] [--check]\n");
                return 0;
            }
            other => {
                err.push_str(&format!(
                    "standard-radar benchmark: error: unrecognized arguments: {}\n",
                    other
                ));
                return 2;
            }
        }
    }
    let result = match compute_benchmark(None, None) {
        Ok(r) => r,
        Err(e) => {
            err.push_str(&format!("{}\n", e));
            return 1;
        }
    };
    if as_json {
        out.push_str(&result.to_python());
        out.push('\n');
    } else {
        let truth_id = result
            .get("truth_id")
            .map(organ_core::json::py_str)
            .unwrap_or_default();
        out.push_str(&format!(
            "真值基准（{}）：样本 data/snapshots/pairs/rounds + data/fixtures/truth-radar-v1.json\n",
            truth_id
        ));
        out.push('\n');
        out.push_str("分事件类型：\n");
        out.push_str(&format!(
            "  {} {} {} {} {}\n",
            pad_right("事件类型", 16),
            pad_left("期望", 8),
            pad_left("命中", 8),
            pad_left("检出率", 12),
            pad_left("误报", 8)
        ));
        if let Some(JsonValue::Object(pairs)) = result.get("by_event_type") {
            for (etype, b) in pairs {
                let expected = b.get("expected").and_then(|v| v.as_i64()).unwrap_or(0);
                let matched = b.get("matched").and_then(|v| v.as_i64()).unwrap_or(0);
                let rate = b
                    .get("detection_rate")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let fp = b
                    .get("false_positives")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                out.push_str(&format!(
                    "  {} {} {} {}% {}\n",
                    pad_right(etype, 16),
                    pad_left(&expected.to_string(), 8),
                    pad_left(&matched.to_string(), 8),
                    pad_left(&format!("{:.1}", rate * 100.0), 11),
                    pad_left(&fp.to_string(), 8)
                ));
            }
        }
        if let Some(t) = result.get("total") {
            let expected = t.get("expected").and_then(|v| v.as_i64()).unwrap_or(0);
            let matched = t.get("matched").and_then(|v| v.as_i64()).unwrap_or(0);
            let rate = t
                .get("detection_rate")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let fp = t
                .get("false_positives")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            out.push_str(&format!(
                "  {} {} {} {}% {}\n",
                pad_right("汇总", 16),
                pad_left(&expected.to_string(), 8),
                pad_left(&matched.to_string(), 8),
                pad_left(&format!("{:.1}", rate * 100.0), 11),
                pad_left(&fp.to_string(), 8)
            ));
        }
        out.push('\n');
        out.push_str("分场景：\n");
        if let Some(JsonValue::Array(rows)) = result.get("scenarios") {
            for s in rows {
                let scenario = s.get("scenario").and_then(|v| v.as_str()).unwrap_or("");
                let expected = s.get("expected").and_then(|v| v.as_i64()).unwrap_or(0);
                let matched = s.get("matched").and_then(|v| v.as_i64()).unwrap_or(0);
                let missing = s.get("missing").and_then(|v| v.as_i64()).unwrap_or(0);
                let extra = s.get("extra").and_then(|v| v.as_i64()).unwrap_or(0);
                out.push_str(&format!(
                    "  {} 期望 {} 命中 {} 漏检 {} 误报 {}\n",
                    pad_right(scenario, 22),
                    pad_left(&expected.to_string(), 2),
                    pad_left(&matched.to_string(), 2),
                    missing,
                    extra
                ));
            }
        }
    }
    if check {
        let t = result.get("total");
        let rate = t
            .and_then(|x| x.get("detection_rate"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let fp = t
            .and_then(|x| x.get("false_positives"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if rate < 1.0 || fp > 0 {
            err.push_str(&format!(
                "基准守门未达标：检出率 {:.1}% / 误报 {}\n",
                rate * 100.0,
                fp
            ));
            return 1;
        }
        out.push_str("基准守门通过：检出率 100%、误报 0。\n");
    }
    0
}
