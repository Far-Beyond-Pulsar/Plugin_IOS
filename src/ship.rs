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
    let (start, env) = start_command(simulator, &udid, &id, &launch.args, &launch.env);
    let start: Vec<&str> = start.iter().map(String::as_str).collect();
    let child = tool::command("xcrun", &start)
        .envs(env.iter().map(|(name, value)| (name, value)))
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

/// Variables that name a file of this machine: nothing to an app elsewhere.
const HOST_ONLY: [&str; 1] = ["PULSAR_PIPELINE_CACHE"];

/// The `xcrun` arguments that start app `id` on `udid`, and the variables to
/// run `xcrun` with. `simctl` passes on what is named `SIMCTL_CHILD_*`;
/// `devicectl` takes them as a JSON object.
fn start_command(
    simulator: bool,
    udid: &str,
    id: &str,
    args: &[String],
    env: &[(String, String)],
) -> (Vec<String>, Vec<(String, String)>) {
    let env = env
        .iter()
        .filter(|(name, _)| !HOST_ONLY.contains(&name.as_str()));
    let words =
        |words: &[&str]| -> Vec<String> { words.iter().map(|word| (*word).to_owned()).collect() };
    let (mut command, own): (Vec<String>, Vec<(String, String)>) = if simulator {
        let command = words(&[
            "simctl",
            "launch",
            "--console-pty",
            "--terminate-running-process",
            udid,
            id,
        ]);
        let env = env
            .map(|(name, value)| (format!("SIMCTL_CHILD_{name}"), value.clone()))
            .collect();
        (command, env)
    } else {
        let mut command: Vec<String> = words(&[
            "devicectl",
            "device",
            "process",
            "launch",
            "--console",
            "--terminate-existing",
            "--device",
            udid,
        ]);
        let variables: serde_json::Map<String, serde_json::Value> = env
            .map(|(name, value)| (name.clone(), value.clone().into()))
            .collect();
        if !variables.is_empty() {
            command.push("--environment-variables".to_owned());
            command.push(serde_json::Value::Object(variables).to_string());
        }
        command.push(id.to_owned());
        (command, Vec::new())
    };
    command.extend_from_slice(args);
    (command, own)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    fn variables() -> Vec<(String, String)> {
        vec![
            ("RUST_BACKTRACE".into(), "1".into()),
            ("PULSAR_PIPELINE_CACHE".into(), "/a/file/here".into()),
        ]
    }

    #[test]
    fn a_simulator_is_given_variables_through_simctls_own_names() {
        let (command, env) = start_command(true, "UDID", "a.b", &text(&["--x"]), &variables());
        assert_eq!(
            command,
            text(&[
                "simctl",
                "launch",
                "--console-pty",
                "--terminate-running-process",
                "UDID",
                "a.b",
                "--x"
            ])
        );
        assert_eq!(env, [("SIMCTL_CHILD_RUST_BACKTRACE".into(), "1".into())]);
    }

    #[test]
    fn a_device_is_given_variables_as_json_before_the_app() {
        let (command, env) = start_command(false, "UDID", "a.b", &text(&["--x"]), &variables());
        assert!(env.is_empty());
        assert_eq!(
            command[6..],
            text(&[
                "--device",
                "UDID",
                "--environment-variables",
                r#"{"RUST_BACKTRACE":"1"}"#,
                "a.b",
                "--x"
            ])
        );
        let (plain, _) = start_command(false, "UDID", "a.b", &[], &[]);
        assert!(!plain.contains(&"--environment-variables".to_owned()));
    }
}
