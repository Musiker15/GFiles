//! Tries the tools on PDFs: `pdf_try <folder for what is made> <files…>`.
use fg_pdf::{Level, Page, Source, Task, Work};
use std::{path::Path, sync::atomic::AtomicBool, time::Instant};
fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let exe = std::env::current_exe().unwrap().with_file_name("pdf_worker.exe");
    let stop = AtomicBool::new(false);
    let out = Path::new(&args[0]);
    let go = |sources: Vec<Source>, work: Work, names: Vec<String>, what: &str| {
        let started = Instant::now();
        let task = Task { sources, work, names };
        let report = fg_pdf::make_with(&exe, &[task], &stop, &|_| {}).unwrap();
        let failed: Vec<_> = report.failed.iter().map(|one| &one.1).collect();
        println!(
            "{what}: {} -> {} KB, {} ms {failed:?}",
            report.before / 1024,
            report.after / 1024,
            started.elapsed().as_millis()
        );
    };
    let mut all = Vec::new();
    for (at, file) in args[1..].iter().enumerate() {
        let path = out.join(format!("{at:02}.pdf"));
        std::fs::copy(file, &path).unwrap();
        let source = Source::new(&path);
        match fg_pdf::look_with(&exe, &source, &stop) {
            Ok(facts) => {
                println!("== {} {facts:?}", Path::new(file).file_name().unwrap().display());
                let odd: Vec<Page> = (0..facts.pages)
                    .filter(|at| at % 2 == 0)
                    .rev()
                    .map(|at| Page { at, turns: 1 })
                    .collect();
                go(
                    vec![source.clone()],
                    Work::Pages(vec![odd]),
                    vec![format!("{at:02}-odd.pdf")],
                    "odd pages",
                );
                for level in [Level::Lossless, Level::Screen, Level::Smallest] {
                    go(
                        vec![source.clone()],
                        Work::Smaller(level),
                        vec![format!("{at:02}-{level:?}.pdf")],
                        &format!("{level:?}"),
                    );
                }
                all.push(source);
            }
            Err(error) => println!("== {} {error}", file.display()),
        }
    }
    go(all, Work::Combine, vec!["all.pdf".into()], "combined");
}
