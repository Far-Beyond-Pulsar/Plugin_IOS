//! Installing a built game on an iPhone, iPad or simulator.
//!
//! A device installs the `.app` [`crate::package`] made of the build.

use std::path::Path;
use std::time::Duration;

use pulsar_platforms::{DeviceKind, RunningGame, ShipOutcome, Shipment, follow, tool};
use smol::process::Stdio;

const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) async fn ship(shipment: Shipment) -> Result<ShipOutcome, String> {
    let udid = shipment
        .device
        .serial
        .clone()
        .ok_or_else(|| format!("{} has no device id", shipment.device.name))?;
    let app = shipment.artifact.clone().ok_or_else(|| {
        format!(
            "The build of {} was not packaged, so there is nothing to install",
            shipment.platform.label()
        )
    })?;
    let path = app.to_string_lossy().into_owned();
    let simulator = shipment.device.kind == DeviceKind::IosSimulator;
    let install: Vec<&str> = if simulator {
        vec!["simctl", "install", &udid, &path]
    } else {
        vec![
            "devicectl",
            "device",
            "install",
            "app",
            "--device",
            &udid,
            &path,
        ]
    };
    run("xcrun", &install, INSTALL_TIMEOUT).await?;
    let Some(launch) = shipment.launch.clone() else {
        return Ok(ShipOutcome::Installed);
    };
    let id = bundle_identifier(&app).await?;
    // Both stay attached to the app and print what it writes, until it ends.
    let mut start: Vec<&str> = if simulator {
        vec![
            "simctl",
            "launch",
            "--console-pty",
            "--terminate-running-process",
            &udid,
            &id,
        ]
    } else {
        vec![
            "devicectl",
            "device",
            "process",
            "launch",
            "--console",
            "--terminate-existing",
            "--device",
            &udid,
            &id,
        ]
    };
    start.extend(launch.args.iter().map(String::as_str));
    let child = tool::command("xcrun", &start)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("xcrun could not start the app: {error}"))?;
    let stop: Option<[String; 4]> = simulator.then(|| {
        [
            "simctl".into(),
            "terminate".into(),
            udid.clone(),
            id.clone(),
        ]
    });
    let output = launch.output;
    Ok(ShipOutcome::Running(RunningGame::new(async move {
        // A simulator's app outlives the console attached to it.
        let _stop = StopOnDrop(stop);
        follow(child, output, String::new()).await
    })))
}

/// Terminates a simulator's app when dropped.
struct StopOnDrop(Option<[String; 4]>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let Some(args) = &self.0 else { return };
        let args = args.each_ref().map(String::as_str);
        let mut command = tool::command("xcrun", &args);
        command.kill_on_drop(false);
        let _ = command.spawn();
    }
}

async fn run(program: &str, args: &[&str], limit: Duration) -> Result<String, String> {
    tool::run_ok(program, args, limit)
        .await
        .map_err(|failure| failure.to_string())
}

/// `CFBundleIdentifier` from an app bundle's `Info.plist`.
async fn bundle_identifier(app: &Path) -> Result<String, String> {
    let plist = app.join("Info.plist").to_string_lossy().into_owned();
    let args = ["-extract", "CFBundleIdentifier", "raw", "-o", "-", &plist];
    run("plutil", &args, COMMAND_TIMEOUT).await
}
