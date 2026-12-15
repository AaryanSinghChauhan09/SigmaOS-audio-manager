#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-audio-manager — PipeWire/PulseAudio control via pactl.
//!
//! Commands:
//!   sinks | sources                 list devices
//!   default-sink|get                show default sink
//!   default-source|get              show default source
//!   set-default-sink <name>
//!   set-default-source <name>
//!   volume get <sink>               volume percent
//!   volume set <sink> <%>
//!   volume adjust <sink> <±%>
//!   mute get <sink>
//!   mute set <sink> <on|off>
//!   suspend <on|off>

use std::process::ExitCode;

use sigmaos_audio_manager::AudioManager;

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-audio-manager: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-audio-manager <command>\n\
         \n\
         commands:\n\
         \x20 sinks | sources\n\
         \x20 default-sink | default-source\n\
         \x20 set-default-sink <name> | set-default-source <name>\n\
         \x20 volume get|set|adjust <sink> [value]\n\
         \x20 mute get|set <sink> [on|off]\n\
         \x20 suspend <on|off>";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        help();
    }
    let mgr = AudioManager::new();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage()
    };
    let rest = &args[1..];

    match cmd {
        "sinks" | "sources" => {
            let res = if cmd == "sinks" {
                mgr.sinks()
            } else {
                mgr.sources()
            };
            match res {
                Ok(devs) => {
                    for d in &devs {
                        println!("{}\t{}\t{}\t{}", d.index, d.name, d.sample_spec, d.state);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "default-sink" | "default-source" => {
            let res = if cmd == "default-sink" {
                mgr.default_sink()
            } else {
                mgr.default_source()
            };
            match res {
                Ok(name) => {
                    println!("{name}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "set-default-sink" | "set-default-source" => {
            let Some(name) = rest.first() else { usage() };
            let res = if cmd == "set-default-sink" {
                mgr.set_default_sink(name)
            } else {
                mgr.set_default_source(name)
            };
            match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            }
        }
        "volume" => {
            let Some(sub) = rest.first().map(String::as_str) else {
                usage()
            };
            match sub {
                "get" => {
                    let Some(sink) = rest.get(1) else { usage() };
                    match mgr.sink_volume(sink) {
                        Ok(v) => {
                            println!("{v}%");
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                }
                "set" => {
                    let (Some(sink), Some(val)) = (rest.get(1), rest.get(2)) else {
                        usage()
                    };
                    let pct = match val.trim_end_matches('%').parse::<u32>() {
                        Ok(v) => v,
                        Err(_) => return fail(format!("bad volume {val}")),
                    };
                    match mgr.set_sink_volume(sink, pct) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(e) => fail(e),
                    }
                }
                "adjust" => {
                    let (Some(sink), Some(val)) = (rest.get(1), rest.get(2)) else {
                        usage()
                    };
                    let delta = match val.parse::<i32>() {
                        Ok(v) => v,
                        Err(_) => return fail(format!("bad delta {val}")),
                    };
                    match mgr.adjust_sink_volume(sink, delta) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(e) => fail(e),
                    }
                }
                _ => usage(),
            }
        }
        "mute" => {
            let Some(sub) = rest.first().map(String::as_str) else {
                usage()
            };
            match sub {
                "get" => {
                    let Some(sink) = rest.get(1) else { usage() };
                    match mgr.sink_mute(sink) {
                        Ok(m) => {
                            println!("{}", if m { "muted" } else { "unmuted" });
                            ExitCode::SUCCESS
                        }
                        Err(e) => fail(e),
                    }
                }
                "set" => {
                    let (Some(sink), Some(val)) = (rest.get(1), rest.get(2)) else {
                        usage()
                    };
                    let mute = match val.as_str() {
                        "on" | "1" | "true" => true,
                        "off" | "0" | "false" => false,
                        _ => return fail(format!("bad mute value {val}")),
                    };
                    match mgr.set_sink_mute(sink, mute) {
                        Ok(()) => ExitCode::SUCCESS,
                        Err(e) => fail(e),
                    }
                }
                _ => usage(),
            }
        }
        "suspend" => {
            let Some(val) = rest.first() else { usage() };
            let sus = match val.as_str() {
                "on" | "1" | "true" => true,
                "off" | "0" | "false" => false,
                _ => return fail(format!("bad suspend value {val}")),
            };
            match mgr.suspend(sus) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => fail(e),
            }
        }
        _ => usage(),
    }
}
