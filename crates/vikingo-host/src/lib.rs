mod audio;
#[path = "../../clipboard_common.rs"]
mod clipboard;
mod cursor;
mod engine;
mod gamepad;
mod input;
#[path = "../../mic_common.rs"]
mod mic;
mod privacy;
mod ui;
#[path = "../../ui_common.rs"]
mod ui_common;
mod video;
mod video_native;
pub use engine::run_cli;
use std::sync::OnceLock;
// Workers share options for their process session.
static CLI_ARGS: OnceLock<Vec<String>> = OnceLock::new();
fn cli_args() -> &'static [String] {
    CLI_ARGS.get().map(Vec::as_slice).unwrap_or_default()
}
pub fn monitor_names() -> Vec<String> {
    video_native::monitor_names()
}
pub fn audio_applications() -> Vec<(u32, String)> {
    audio::applications()
}
pub fn mic_outputs() -> Vec<String> {
    mic::endpoint_names(false)
}
pub fn vigem_ready() -> bool {
    vigem_client::Client::connect().is_ok()
}
pub fn run_legacy() -> Result<(), Box<dyn std::error::Error>> {
    ui::run().map_err(Into::into)
}
pub fn attach_cli_console() {
    ui_common::attach_cli_console();
}
