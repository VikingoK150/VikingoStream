#![cfg_attr(not(test), windows_subsystem = "windows")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = if args.is_empty() {
        vikingo_client::run_legacy()
    } else {
        vikingo_client::attach_cli_console();
        vikingo_client::run_cli(&args)
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
