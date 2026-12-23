#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-audio-manager: PipeWire/PulseAudio control via `pactl`.
//!
//! Enumerates sinks and sources, reads/sets the default sink and
//! source, gets and sets volume, and toggles mute — all through the
//! real `pactl` backend (`SIGMAOS_PACTL` overridable for tests).
//! Parsers are pure; commands fail fast on backend errors.

use std::fmt;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug)]
pub enum AudioError {
    BackendNotFound,
    BackendFailed { args: Vec<String>, stderr: String },
    Parse(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendNotFound => write!(f, "pactl not found"),
            Self::BackendFailed { args, stderr } => {
                write!(f, "pactl {} failed: {}", args.join(" "), stderr.trim())
            }
            Self::Parse(m) => write!(f, "pactl output parse error: {m}"),
        }
    }
}

impl std::error::Error for AudioError {}

/// A sink or source device from `pactl list short`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// Index (first column of `pactl list short`).
    pub index: u32,
    /// PulseAudio/PipeWire name, e.g. `alsa_output.pci-0000_00_1f.3.analog-stereo`.
    pub name: String,
    /// Module that provides the device.
    pub module: String,
    /// Sample spec, e.g. `s16le 2ch 48000Hz`.
    pub sample_spec: String,
    /// State: RUNNING / SUSPENDED / IDLE / ...
    pub state: String,
    /// Whether this is the default for its role.
    pub is_default: bool,
}

/// pactl backend handle.
pub struct AudioManager {
    bin: PathBuf,
}

impl AudioManager {
    /// `$SIGMAOS_PACTL` override, else `pactl` on PATH.
    pub fn new() -> Self {
        let bin = std::env::var_os("SIGMAOS_PACTL")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("pactl"));
        Self { bin }
    }

    fn run(&self, args: &[&str]) -> Result<String, AudioError> {
        let out = Command::new(&self.bin)
            .args(args)
            .output()
            .map_err(|_| AudioError::BackendNotFound)?;
        if !out.status.success() {
            return Err(AudioError::BackendFailed {
                args: args.iter().map(|s| s.to_string()).collect(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// All sinks: `pactl list short sinks`.
    pub fn sinks(&self) -> Result<Vec<AudioDevice>, AudioError> {
        Ok(parse_short(&self.run(&["list", "short", "sinks"])?, true))
    }

    /// All sources: `pactl list short sources`.
    pub fn sources(&self) -> Result<Vec<AudioDevice>, AudioError> {
        Ok(parse_short(
            &self.run(&["list", "short", "sources"])?,
            false,
        ))
    }

    /// Current default sink name.
    pub fn default_sink(&self) -> Result<String, AudioError> {
        self.run(&["get-default-sink"])
            .map(|s| s.trim().to_string())
    }

    /// Current default source name.
    pub fn default_source(&self) -> Result<String, AudioError> {
        self.run(&["get-default-source"])
            .map(|s| s.trim().to_string())
    }

    /// Set the default sink by name.
    pub fn set_default_sink(&self, name: &str) -> Result<(), AudioError> {
        self.run(&["set-default-sink", name]).map(|_| ())
    }

    /// Set the default source by name.
    pub fn set_default_source(&self, name: &str) -> Result<(), AudioError> {
        self.run(&["set-default-source", name]).map(|_| ())
    }

    /// Volume percent for a sink: `pactl get-sink-volume <name>`.
    pub fn sink_volume(&self, sink: &str) -> Result<u32, AudioError> {
        let out = self.run(&["get-sink-volume", sink])?;
        parse_volume(&out)
    }

    /// Set sink volume to an absolute percent: `pactl set-sink-volume`.
    pub fn set_sink_volume(&self, sink: &str, percent: u32) -> Result<(), AudioError> {
        if percent > 150 {
            return Err(AudioError::Parse(format!("volume {percent}% out of range")));
        }
        self.run(&["set-sink-volume", sink, &format!("{percent}%")])
            .map(|_| ())
    }

    /// Adjust sink volume relatively: `pactl set-sink-volume +5%`.
    pub fn adjust_sink_volume(&self, sink: &str, delta: i32) -> Result<(), AudioError> {
        let sign = if delta >= 0 { "+" } else { "" };
        self.run(&["set-sink-volume", sink, &format!("{sign}{delta}%")])
            .map(|_| ())
    }

    /// Mute state of a sink: `pactl get-sink-mute <name>` → "Mute: yes/no".
    pub fn sink_mute(&self, sink: &str) -> Result<bool, AudioError> {
        let out = self.run(&["get-sink-mute", sink])?;
        Ok(out.to_ascii_lowercase().contains("yes"))
    }

    /// Set sink mute: `pactl set-sink-mute <name> 1|0`.
    pub fn set_sink_mute(&self, sink: &str, mute: bool) -> Result<(), AudioError> {
        self.run(&["set-sink-mute", sink, if mute { "1" } else { "0" }])
            .map(|_| ())
    }

    /// Suspend/resume the whole server.
    pub fn suspend(&self, suspend: bool) -> Result<(), AudioError> {
        self.run(&["suspend", if suspend { "1" } else { "0" }])
            .map(|_| ())
    }
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse `pactl list short sinks|sources` output.
///
/// Format: `index<TAB>name<TAB>module<TAB>sample-spec<TAB>state`
/// with a `*` prefix on the default device's name... actually pactl
/// marks the default with the name having no marker in `list short`;
/// we detect default via the `*` in `list` (long). For short output
/// we mark `is_default` when the name matches what callers pass, or
/// leave false — callers compare against `default_sink()`.
pub fn parse_short(text: &str, _is_sink: bool) -> Vec<AudioDevice> {
    let mut devs = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 {
            continue;
        }
        let Ok(index) = f[0].trim().parse::<u32>() else {
            continue;
        };
        devs.push(AudioDevice {
            index,
            name: f[1].to_string(),
            module: f[2].to_string(),
            sample_spec: f[3].to_string(),
            state: f[4].to_string(),
            is_default: false,
        });
    }
    devs
}

/// Parse `pactl get-sink-volume` output: "Volume: front-left: 65536 / 100% / ...".
pub fn parse_volume(text: &str) -> Result<u32, AudioError> {
    // Take the first percentage token.
    for tok in text.split_whitespace() {
        if let Some(pct) = tok.strip_suffix('%') {
            if let Ok(v) = pct.trim().parse::<u32>() {
                return Ok(v);
            }
        }
    }
    Err(AudioError::Parse(format!(
        "no volume percentage in: {}",
        text.trim()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Mutex;

    // Tests mutate process env vars; serialize them.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn test_parse_short_sinks() {
        let text = "55\talsa_output.pci-0000_00_1f.3.analog-stereo\tmodule-alsa-card.c\ts16le 2ch 48000Hz\tSUSPENDED\n56\talsa_output.pci-0000_01_00.1.hdmi-stereo\tmodule-alsa-card.c\ts16le 2ch 48000Hz\tIDLE\n";
        let devs = parse_short(text, true);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].index, 55);
        assert!(devs[0].name.contains("analog-stereo"));
        assert_eq!(devs[1].state, "IDLE");
    }

    #[test]
    fn test_parse_volume() {
        let out = "Volume: front-left: 32768 /  50% / -18.06 dB,   front-right: 32768 /  50% / -18.06 dB\n        balance 0.00";
        assert_eq!(parse_volume(out).unwrap(), 50);
    }

    #[test]
    fn test_parse_volume_multi_channel() {
        let out = "Volume: mono: 65536 / 100% / 0.00 dB";
        assert_eq!(parse_volume(out).unwrap(), 100);
    }

    #[test]
    fn test_parse_volume_garbage() {
        assert!(parse_volume("no percent here").is_err());
    }

    #[test]
    fn test_backend_not_found() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SIGMAOS_PACTL", "/nonexistent/pactl");
        let m = AudioManager::new();
        assert!(matches!(m.sinks(), Err(AudioError::BackendNotFound)));
        std::env::remove_var("SIGMAOS_PACTL");
    }

    #[test]
    fn test_volume_range_validation() {
        let _g = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("SIGMAOS_PACTL", "/bin/true");
        let m = AudioManager::new();
        assert!(m.set_sink_volume("x", 200).is_err());
        assert!(m.set_sink_volume("x", 100).is_ok());
        std::env::remove_var("SIGMAOS_PACTL");
    }
}
