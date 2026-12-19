#![cfg_attr(not(test), windows_subsystem = "windows")]
#[path = "../../clipboard_common.rs"]
#[allow(dead_code)]
mod clipboard;
#[path = "../../ui_common.rs"]
#[allow(dead_code)]
mod ui_common;
#[path = "../../web_ui.rs"]
mod web_ui;
#[derive(Debug, PartialEq, Eq)]
enum Route<'a> {
    Host(&'a [String]),
    Client(&'a [String]),
    Launcher(Option<&'a str>),
}
fn route(args: &[String]) -> Result<Route<'_>, &'static str> {
    match args {
        [flag, role, rest @ ..] if flag == "--role" => match role.as_str() {
            "host" => Ok(Route::Host(rest)),
            "client" => Ok(Route::Client(rest)),
            _ => Err("Rol CLI invalido."),
        },
        [] => Ok(Route::Launcher(None)),
        [initial] if initial == "--minimized" => Ok(Route::Launcher(Some(initial))),
        [initial]
            if initial.starts_with("vikingo://")
                || initial.to_ascii_lowercase().ends_with(".vikingo") =>
        {
            Ok(Route::Launcher(Some(initial)))
        }
        _ => Err("Uso: VikingoStream --role host|client [opciones]"),
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match route(&args)? {
        Route::Host(rest) => {
            ui_common::attach_cli_console();
            vikingo_host::run_cli(rest)
        }
        Route::Client(rest) => {
            ui_common::attach_cli_console();
            vikingo_client::run_cli(rest)
        }
        Route::Launcher(initial) => {
            let result = web_ui::run(
                vikingo_host::monitor_names(),
                vikingo_host::mic_outputs(),
                vikingo_client::mic_inputs(),
                Some(vikingo_host::vigem_ready),
                initial,
            );
            if let Err(ref error) = result {
                web_ui::runtime_error(error.as_ref());
            }
            result
        }
    }
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cli_routes_role_and_profile() {
        let host = ["--role", "host", "--list-monitors"].map(str::to_owned);
        let client = ["--role", "client", "--mode", "load-test"].map(str::to_owned);
        assert_eq!(route(&host), Ok(Route::Host(&host[2..])));
        assert_eq!(route(&client), Ok(Route::Client(&client[2..])));
        assert_eq!(route(&[]), Ok(Route::Launcher(None)));
        let profile = ["test.vikingo".to_owned()];
        assert_eq!(route(&profile), Ok(Route::Launcher(Some("test.vikingo"))));
        assert!(route(&["--role".into(), "unknown".into()]).is_err());
    }
}
