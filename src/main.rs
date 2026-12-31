use std::process::ExitCode;

fn main() -> ExitCode {
    timeturner::run(std::env::args_os())
}
