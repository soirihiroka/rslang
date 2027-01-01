// Pinned performance profiler contracts at 3024065830519bee5e45a13599ee5a6051edd90b.
use std::{ffi::CString, time::Duration};

use rslang::{
    castable::SlangUnknown,
    performance_profiler::{PerformanceProfiler, SlangProfiler},
    slang_profile, slang_profile_section,
};

fn operation() {
    {
        slang_profile!();
    }
    {
        slang_profile!();
    }
    slang_profile_section!(Frontend);
    slang_profile_section!(Backend);
}

#[test]
fn scopes_are_thread_local_and_snapshots_outlive_the_profiler() {
    let p = PerformanceProfiler::get_profiler();
    p.dispose();
    operation();
    operation();
    std::thread::spawn(|| {
        let p = PerformanceProfiler::get_profiler();
        assert_eq!(p.snapshot().entry_count(), 0);
        operation();
        assert_eq!(p.snapshot().entry_invocation_times(0), 2);
    })
    .join()
    .unwrap();
    let snapshot = p.snapshot();
    p.clear();
    assert_eq!(p.snapshot().entry_count(), 0);
    assert_eq!(snapshot.entry_count(), 3);
    for (i, name) in [c"operation", c"Frontend", c"Backend"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(snapshot.entry_name(i as u32), Some(name));
        assert_eq!(
            snapshot.entry_invocation_times(i as u32),
            if i == 0 { 4 } else { 2 }
        );
    }
    assert!(snapshot.query::<SlangUnknown>().is_err());
    assert_eq!(
        snapshot.query::<SlangProfiler>().unwrap().get(),
        snapshot.get()
    );
    assert_eq!(snapshot.entry_name(u32::MAX), None);
    assert_eq!(snapshot.entry_time_ms(3), 0);
    assert_eq!(snapshot.entry_invocation_times(3), 0);
}

#[test]
fn entries_use_name_identity_and_reports_preserve_the_count_threshold() {
    let a = CString::new("repeat").unwrap();
    let b = a.clone();
    let long = CString::new(vec![b'z'; 600]).unwrap();
    let profile = PerformanceProfiler::default();
    for _ in 0..50 {
        profile.enter_function(&a);
    }
    for _ in 0..51 {
        profile.enter_function(&b);
    }
    profile.enter_function(&long);
    let mut report = Vec::new();
    profile.get_result(&mut report);
    let rows: Vec<_> = report.split(|&c| c == b'\n').collect();
    assert!(!rows[0].ends_with(b"ms/op"));
    assert!(rows[1].ends_with(b"ms/op"));
    assert_eq!(rows[2].len(), 511);
    let mut ctx = profile.enter_function(c"timed");
    ctx.start_time -= Duration::from_millis(2500);
    profile.exit_function(ctx);
    let snapshot = profile.snapshot();
    profile.dispose();
    assert_eq!(snapshot.entry_count(), 4);
    assert_eq!(snapshot.entry_invocation_times(0), 50);
    assert_eq!(snapshot.entry_invocation_times(1), 51);
    assert_eq!(snapshot.entry_name(2).unwrap().to_bytes(), &[b'z'; 255]);
    assert!(snapshot.entry_time_ms(3) >= 2500);
}

#[test]
fn negative_elapsed_time_stays_signed() {
    let p = PerformanceProfiler::default();
    let mut context = p.enter_function(c"future");
    context.start_time += Duration::from_secs(60);
    p.exit_function(context);
    assert!(p.snapshot().entry_time_ms(0) < 0);
}
