// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // run by ssh as the ProxyCommand of a session that goes through a VPN: only copies bytes
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "wg-pipe") {
        std::process::exit(chickenwing_lib::wg_pipe(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "wg-jump") {
        std::process::exit(chickenwing_lib::wg_jump(&args[2..]));
    }
    // run by a background ssh or git that has a question
    if std::env::var_os(chickenwing_lib::ASKPASS_ENV).is_some() {
        std::process::exit(chickenwing_lib::askpass_helper(&args[1..]));
    }
    chickenwing_lib::run()
}
