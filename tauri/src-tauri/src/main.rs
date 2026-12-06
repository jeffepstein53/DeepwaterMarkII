// Prevents an additional console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `Deepwater --mcp-stdio`: the MCP server Claude Code and Claude Desktop start (no window, no Dock icon); it relays
    // tool calls to the Deepwater open on this computer (crates/dw-ai/src/mcp_bridge.rs)
    let args: Vec<String> = std::env::args().collect();
    // `Deepwater --daemon`: no window, the data domains only, while the app is closed (crates/dw-daemon); the OS starts
    // it at login, the app as it quits
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    if args.iter().any(|a| a == "--daemon") {
        std::process::exit(dw_daemon::run_desktop());
    }
    if dw_ai::mcp_bridge::wanted(&args) {
        std::process::exit(dw_ai::mcp_stdio());
    }
    // `Deepwater --complete-ml-references`: no window; references added to older ML runs, then quit
    if args.iter().any(|a| a == "--complete-ml-references") {
        std::process::exit(deepwater_lib::complete_ml_references());
    }
    deepwater_lib::run()
}
