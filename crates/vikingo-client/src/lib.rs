mod audio;
#[path = "../../clipboard_common.rs"]
mod clipboard;
mod decoder;
mod engine;
mod gamepad;
mod input;
#[path = "../../mic_common.rs"]
mod mic;
mod overlay;
mod renderer;
mod ui;
#[path = "../../ui_common.rs"]
mod ui_common;
pub use engine::run_cli;
use std::sync::OnceLock;
// Workers share options for their process session.
static CLI_ARGS: OnceLock<Vec<String>> = OnceLock::new();
fn cli_args() -> &'static [String] {
    CLI_ARGS.get().map(Vec::as_slice).unwrap_or_default()
}
pub fn mic_inputs() -> Vec<String> {
    mic::endpoint_names(true)
}
pub fn run_legacy() -> Result<(), Box<dyn std::error::Error>> {
    ui::run().map_err(Into::into)
}
pub fn attach_cli_console() {
    ui_common::attach_cli_console();
}
