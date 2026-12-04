// pigeoncoop: headless recording/query CLI entry point (FOUND-901).
// stdout carries exactly one JSON document; diagnostics go to stderr.

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = pigeoncoop_cli::run(&args, &mut std::io::stdin().lock(), std::env::var(pigeoncoop_cli::DB_ENV).ok());
    let mut err = std::io::stderr().lock();
    for line in &outcome.diagnostics {
        let _ = writeln!(err, "{line}");
    }
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", outcome.stdout);
    let _ = out.flush();
    std::process::exit(outcome.exit_code);
}
