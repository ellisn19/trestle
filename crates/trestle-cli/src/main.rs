use std::env;
use std::process::ExitCode;

use trestle_core as _;

const USAGE: &str = "Usage: trestle [--help]

Controls a running Trestle app. No subcommands yet.";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("trestle: unrecognized arguments: {}", args.join(" "));
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
