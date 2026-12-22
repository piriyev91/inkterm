//! T-BENCH `actor_cpu` (docs/specs/ai-motion.md section 4): the CPU of the whole application while a
//! "working" clip loops, minus the same run without a status. The real RELEASE binary runs hidden;
//! run it ALONE (`just bench-actor`). The step on the main thread has a budget of 0.50 ms
//! (median); the CPU share is reported.

#![cfg(feature = "e2e-hooks")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::actor_e2e::{field, run};

fn cpu_children() -> f64 {
    // SAFETY: `getrusage` fills the zeroed struct it is given; no other memory is touched.
    let ru = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        assert_eq!(
            libc::getrusage(libc::RUSAGE_CHILDREN, std::ptr::addr_of_mut!(ru)),
            0
        );
        ru
    };
    let secs = |t: libc::timeval| t.tv_sec as f64 + f64::from(t.tv_usec) / 1e6;
    secs(ru.ru_utime) + secs(ru.ru_stime)
}

#[test]
#[ignore = "release measurement, needs a GUI session: just bench-actor"]
fn actor_cpu() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: measure the release build (just bench-actor)");
        return;
    }
    let pin = "[effects]\nai_motion_working = \"robot\"\n";
    let mut shares = Vec::new();
    for _ in 0..3 {
        let measure = |script: &str| {
            let before = cpu_children();
            let err = run(script, 9000, true, pin);
            (cpu_children() - before, err)
        };
        let (base, _) = measure("sleep 1; sleep 30");
        let (with, err) = measure("sleep 1; printf '\\033]7501;state=working\\033\\\\'; sleep 30");
        let us = field(&err, "median_us");
        let share = (with - base) / 7.5 * 100.0;
        eprintln!("actor cpu: {share:.1}% of one core, step {us} us (median)");
        assert!(us <= 500, "step {us} us");
        shares.push(share);
    }
    shares.sort_by(f64::total_cmp);
    eprintln!(
        "actor cpu: median {:.1}% of one core while a clip loops",
        shares[1]
    );
}
