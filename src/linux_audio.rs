use anyhow::{Context, Result, bail, ensure};
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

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
    let mut command = Command::new("pactl")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(
            "Install pactl and start PipeWire-Pulse or PulseAudio to create the microphone.",
        )?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while command.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            let _ = command.kill();
            let _ = command.wait();
            bail!("The audio server did not respond while setting up Soundboard Microphone.");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = command.wait_with_output()?;
    ensure!(
        output.status.success(),
        "Couldn't set up Soundboard Microphone. {}",
        String::from_utf8_lossy(&output.stderr).trim(),
    );
    Ok(String::from_utf8(output.stdout)?)
}
