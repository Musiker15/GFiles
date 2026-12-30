//! Stands in for GFiles.exe in the tests of `gfiles`: it prints its arguments and waits for whoever started it to go, when
//! they say so.

use std::io::{self, Read, Write};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.display().to_string())
        .collect();
    println!("{}", args.join("|"));
    eprintln!("an error ü");
    if args.iter().any(|arg| arg == "wait") {
        let _ = io::stdout().flush();
        let _ = io::copy(&mut io::stdin().lock().take(1 << 20), &mut io::sink());
        // What a conversion does: it stops and clears up.
        std::fs::write(&args[2], "stopped").expect("a file");
    }
    std::process::exit(i32::from(args.iter().any(|arg| arg == "fail")));
}
