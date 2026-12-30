//! Stands in for GFiles.exe in the tests of `gfiles`: it prints its arguments and waits for whoever started it to go, when
//! they say so, prints more than fits in a pipe, or starts a program that lives on.

use std::io::{self, Read, Write};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.display().to_string())
        .collect();
    println!("{}", args.join("|"));
    eprintln!("an error ü");
    let does = |what: &str| args.iter().any(|arg| arg == what);
    if does("flood") {
        for line in 0..20_000 {
            println!("{line:05}");
        }
    }
    if does("live") {
        // As it starts its window.
        let own = std::env::current_exe().expect("this program");
        let args = ["sleep".into()];
        glint_win::process::start_alone(&own, &args, &std::env::temp_dir()).expect("started");
    }
    if does("sleep") {
        std::thread::sleep(std::time::Duration::from_secs(8));
    }
    if does("wait") {
        let _ = io::stdout().flush();
        let _ = io::copy(&mut io::stdin().lock().take(1 << 20), &mut io::sink());
        // What a conversion does: it stops and clears up.
        std::fs::write(&args[2], "stopped").expect("a file");
    }
    std::process::exit(i32::from(does("fail")));
}
