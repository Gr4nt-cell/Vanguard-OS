//! vgctl: talk to vanguard-init from a shell.
//!
//!   vgctl status              services and hardware status
//!   vgctl reboot [bootloader|recovery]
//!   vgctl poweroff

use std::io::Write;
use std::process::ExitCode;

const RUN: &str = "/run/vanguard";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["status"] => {
            println!("Hardware");
            for (name, state, detail) in vg_sys::status::all() {
                println!("  {name:<10} {:<8} {detail}", state.as_str());
            }
            println!("Services");
            match std::fs::read_to_string(format!("{RUN}/services")) {
                Ok(t) => t.lines().for_each(|l| println!("  {l}")),
                Err(e) => println!("  (unavailable: {e})"),
            }
            ExitCode::SUCCESS
        }
        w if vg_sys::power::PowerAction::parse(w).is_some() => {
            let line = format!("{}\n", w.join(" "));
            match std::fs::OpenOptions::new()
                .write(true)
                .open(format!("{RUN}/initctl"))
                .and_then(|mut f| f.write_all(line.as_bytes()))
            {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("vgctl: could not reach init: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("usage: vgctl [status | reboot [bootloader|recovery] | poweroff]");
            ExitCode::from(2)
        }
    }
}
