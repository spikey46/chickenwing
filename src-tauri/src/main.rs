// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // run by ssh as the ProxyCommand of a session that goes through a VPN: only copies bytes
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "wg-pipe") {
        std::process::exit(chickenwing_lib::wg_pipe(&args[2..]));
    }
    chickenwing_lib::run()
}
