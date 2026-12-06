use anyhow::{Context, Result, ensure};
use std::process::Command;

pub const SINK: &str = "meme_soundboard_mix";
pub const SOURCE: &str = "meme_soundboard_microphone";

pub fn prepare_microphone() -> Result<()> {
    let sink = if exists("sinks", SINK)? {
        None
    } else {
        Some(pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={SINK}"),
            r#"sink_properties='device.description="Meme Soundboard Mix"'"#,
            "channels=2",
        ])?)
    };
    let create_source = || -> Result<()> {
        if !exists("sources", SOURCE)? {
            pactl(&[
                "load-module",
                "module-remap-source",
                &format!("master={SINK}.monitor"),
                &format!("source_name={SOURCE}"),
                r#"source_properties='device.description="Soundboard Microphone"'"#,
                "channels=2",
            ])?;
        }
        Ok(())
    };
    let result = create_source();
    if result.is_err()
        && let Some(sink) = sink
    {
        let _ = pactl(&["unload-module", sink.trim()]);
    }
    result
}

fn exists(kind: &str, name: &str) -> Result<bool> {
    let devices = pactl(&["list", "short", kind])?;
    Ok(devices
        .lines()
        .any(|line| line.split('\t').nth(1) == Some(name)))
}

fn pactl(args: &[&str]) -> Result<String> {
    let output = Command::new("pactl").args(args).output().context(
        "Install pactl and start PipeWire-Pulse or PulseAudio to create the microphone.",
    )?;
    ensure!(
        output.status.success(),
        "Couldn't set up Soundboard Microphone. {}",
        String::from_utf8_lossy(&output.stderr).trim(),
    );
    Ok(String::from_utf8(output.stdout)?)
}
