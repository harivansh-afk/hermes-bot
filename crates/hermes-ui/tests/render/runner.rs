use std::io::Write as _;
use std::process::{Command, exit};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use gpui_kit::HeadlessAppContext;

pub(crate) type Section = (&'static str, &'static str, fn(&mut HeadlessAppContext));

const MAX_WORKERS: usize = 4;

pub(crate) fn run(sections: &[Section], sources: &[(&str, &str)]) {
    let mut picks = Vec::new();
    for arg in std::env::args().skip(1).filter(|arg| !arg.starts_with('-')) {
        if arg == "composer" {
            picks.extend(
                sections
                    .iter()
                    .filter(|(name, _, _)| name.contains("composer"))
                    .map(|(name, _, _)| (*name).to_owned()),
            );
            continue;
        }
        if !arg.contains('/') {
            picks.push(arg);
            continue;
        }
        let Some((_, area)) = sources.iter().find(|(source, _)| arg.contains(source)) else {
            println!("{arg} has no render area, so every section runs");
            return run_children(sections);
        };
        println!("{arg} runs the {area} sections");
        picks.push((*area).to_owned());
    }
    if picks.is_empty() {
        run_children(sections);
    } else {
        run_in_process(sections, &picks);
    }
}

fn run_in_process(sections: &[Section], picks: &[String]) {
    let picked = |name: &str, area: &str| picks.iter().any(|pick| pick == name || pick == area);
    for pick in picks {
        assert!(
            sections
                .iter()
                .any(|(name, area, _)| pick == name || pick == area),
            "no render section or area is called {pick}"
        );
    }
    for (name, _, section) in sections.iter().filter(|(name, area, _)| picked(name, area)) {
        let start = Instant::now();
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(hermes_ui::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        section(&mut cx);
        println!("{name} passed in {:.1}s", start.elapsed().as_secs_f32());
    }
}

fn run_children(sections: &[Section]) {
    let exe = std::env::current_exe().unwrap();
    let workers = thread::available_parallelism().map_or(1, |n| n.get().min(MAX_WORKERS));
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    let start = Instant::now();
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((name, _, _)) = sections.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let out = Command::new(&exe).arg(name).output().unwrap();
                    let mut stdout = std::io::stdout().lock();
                    stdout.write_all(&out.stdout).unwrap();
                    stdout.write_all(&out.stderr).unwrap();
                    if !out.status.success() {
                        writeln!(stdout, "{name} FAILED").unwrap();
                        failed.lock().unwrap().push(*name);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    println!(
        "{} render sections on {workers} workers in {:.0}s",
        sections.len(),
        start.elapsed().as_secs_f32()
    );
    if !failed.is_empty() {
        eprintln!("failed render sections: {}", failed.join(" "));
        exit(1);
    }
}
