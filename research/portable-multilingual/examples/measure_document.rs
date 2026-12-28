use allaloud_language_planner_probe::{document::*, *};
use std::time::Instant;
fn main() {
    let p = Profile {
        mode: Mode::Auto,
        default: Language::En,
        fallback: Some(Language::En),
        generation: 1,
        voices: ["en", "he", "ru"].map(|id| {
            Some(Voice {
                provider: "local-synthetic",
                opaque_id: id,
                rate: 0,
                available: true,
                offline: true,
            })
        }),
    };
    for (name, s) in [
        (
            "ordinary-1MB",
            "Open the document and verify the text. ".repeat(27000),
        ),
        (
            "mixed-1MB",
            "שלום Settings документы 👩🏽‍💻 é 🇮🇱\r\n".repeat(15000),
        ),
    ] {
        let mut ts = Vec::new();
        let mut totals = (0, 0, 0);
        for i in 0..23 {
            let t = Instant::now();
            let mut d = DocumentPlanner::new(Admission::Ordinary, p, &[], &[], 1, None).unwrap();
            let mut o = DocumentFragment::default();
            let mut at = 0;
            let mut records = 0;
            let mut runs = 0;
            let mut evidence = 0;
            loop {
                match d.next_fragment(1, 1, &mut o, |_| evidence += 1).unwrap() {
                    Status::NeedInput => {
                        let n = 4093.min(d.room()).min(s.len() - at);
                        d.feed(1, 1, &s.as_bytes()[at..at + n], at + n == s.len())
                            .unwrap();
                        at += n;
                    }
                    Status::Fragment => {
                        records += 1;
                        runs += o.runs.len();
                    }
                    Status::Done => break,
                }
            }
            assert_eq!(d.offset().utf8, s.len());
            totals = (records, runs, evidence);
            if i >= 3 {
                ts.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            std::hint::black_box(totals);
        }
        ts.sort_by(f64::total_cmp);
        let p50 = ts[9];
        let p95 = ts[18];
        println!("{name}: bytes={} n=20 p50={p50:.2}ms p95={p95:.2}ms throughput_mib_s={:.2} fragments={} runs={} evidence={}",s.len(),s.len() as f64/1048576.0/(p50/1000.0),totals.0,totals.1,totals.2);
    }
    println!(
        "input_buffer_bound={} output_text_bound={} output_run_buffer_bound={}",
        MAX_UNIT_BYTES,
        MAX_FRAGMENT_BYTES,
        MAX_RUNS * std::mem::size_of::<Run>()
    );
}
