use allaloud_language_planner_probe::*;
use std::time::Instant;
fn main() {
    let profile = Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: Some(Language::En),
        generation: 1,
        voices: ["en", "he", "ru"].map(|id| {
            Some(Voice {
                provider: "synthetic",
                opaque_id: id,
                rate: 0,
                available: true,
                offline: true,
            })
        }),
    };
    let mut reusable = Fragment::default();
    let cases = [
        ("short", "שלום Settings документы".to_string(), 5000),
        (
            "ordinary-11K",
            "Open the document and verify the text. ".repeat(300),
            500,
        ),
        ("mixed-14K", "שלום Settings документы ".repeat(400), 500),
        ("alternating-10K", "אa".repeat(3500), 200),
    ];
    for (name, input, n) in cases {
        let mut us = Vec::with_capacity(n);
        let mut totals = (0, 0, 0);
        for i in 0..n + 20 {
            let t = Instant::now();
            let Plan::Active(mut p) =
                plan(Sensitivity::Ordinary(&input), profile, &[], &[], 1, None).unwrap()
            else {
                unreachable!()
            };
            let (mut f, mut runs, mut evidence) = (0, 0, 0);
            while p
                .next_fragment(1, 1, &mut reusable, |_| evidence += 1)
                .unwrap()
            {
                f += 1;
                runs += reusable.runs.len();
            }
            assert_eq!(p.offset().utf8, input.len());
            totals = (f, runs, evidence);
            if i >= 20 {
                us.push(t.elapsed().as_nanos() as f64 / 1000.0);
            }
            std::hint::black_box(totals);
        }
        us.sort_by(f64::total_cmp);
        let pct = |p: usize| us[(n * p).div_ceil(100) - 1];
        println!("{name}: bytes={} n={n} p50={:.2}us p95={:.2}us p99={:.2}us fragments={} runs={} evidence={}",input.len(),pct(50),pct(95),pct(99),totals.0,totals.1,totals.2);
    }
    println!(
        "planner_bytes={} run_buffer_max_bytes={}",
        std::mem::size_of::<Planner>(),
        MAX_RUNS * std::mem::size_of::<Run>()
    );
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(hwm) = status.lines().find(|line| line.starts_with("VmHWM:")) {
            println!("process_peak_rss={hwm}");
        }
    }
}
