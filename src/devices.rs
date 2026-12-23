//! iPhones, iPads and iOS Simulators.
//!
//! A Mac asks Xcode, and can ship to what it finds. Elsewhere an Apple device
//! on USB is still listed, so it is clear it was seen and why it cannot be
//! chosen.

use std::time::Duration;

use pulsar_platforms::tool::{self, ToolError};
use pulsar_platforms::{ConnectedDevice, DeviceKind, Readiness, TargetPlatform};

const QUERY_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) async fn scan() -> Result<Vec<ConnectedDevice>, String> {
    if cfg!(target_os = "macos") {
        let (simulators, devices) = smol::future::zip(simulators(), xcode_devices()).await;
        let mut found = simulators?;
        found.extend(devices?);
        Ok(found)
    } else if cfg!(windows) {
        usb_windows().await
    } else {
        usb_libimobiledevice().await
    }
}

/// What a tool printed, or nothing when it is not installed.
async fn listing(program: &str, args: &[&str]) -> Result<String, String> {
    match tool::run(program, args, QUERY_TIMEOUT).await {
        Ok(output) if output.success => Ok(output.stdout),
        Ok(output) => Err(format!("{program} failed: {}", output.stderr.trim())),
        Err(ToolError::Missing) => Ok(String::new()),
        Err(ToolError::Failed(why)) => Err(why),
    }
}

fn apple(
    kind: DeviceKind,
    udid: &str,
    name: &str,
    detail: String,
    readiness: Readiness,
) -> ConnectedDevice {
    let (prefix, platform) = match kind {
        DeviceKind::IosSimulator if cfg!(target_arch = "aarch64") => {
            ("ios-sim", TargetPlatform::IosAarch64Sim)
        }
        DeviceKind::IosSimulator => ("ios-sim", TargetPlatform::IosX86_64),
        _ => ("ios", TargetPlatform::IosAarch64),
    };
    ConnectedDevice {
        id: format!("{prefix}:{udid}"),
        name: name.to_owned(),
        kind,
        platforms: vec![platform],
        serial: Some(udid.to_owned()),
        detail,
        readiness,
    }
}

// ── Xcode ───────────────────────────────────────────────────────────────────

/// Booted simulators: an app can only be installed on a running one.
async fn simulators() -> Result<Vec<ConnectedDevice>, String> {
    let json = listing("xcrun", &["simctl", "list", "devices", "booted", "--json"]).await?;
    Ok(parse_simulators(&json))
}

/// Parse `simctl list devices --json`.
fn parse_simulators(json: &str) -> Vec<ConnectedDevice> {
    let json: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let Some(runtimes) = json["devices"].as_object() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (runtime, entries) in runtimes {
        // Watches, televisions and headsets are simulated too.
        if !runtime.contains("SimRuntime.iOS-") {
            continue;
        }
        for entry in entries.as_array().into_iter().flatten() {
            if entry["state"] != "Booted" {
                continue;
            }
            if let (Some(udid), Some(name)) = (entry["udid"].as_str(), entry["name"].as_str()) {
                found.push(apple(
                    DeviceKind::IosSimulator,
                    udid,
                    name,
                    format!("Simulator · {}", pretty_runtime(runtime)),
                    Readiness::Ready,
                ));
            }
        }
    }
    found
}

/// `com.apple.CoreSimulator.SimRuntime.iOS-18-0` -> `iOS 18.0`.
fn pretty_runtime(runtime: &str) -> String {
    let short = runtime.rsplit('.').next().unwrap_or(runtime);
    match short.split_once('-') {
        Some((os, version)) => format!("{os} {}", version.replace('-', ".")),
        None => short.to_owned(),
    }
}

async fn xcode_devices() -> Result<Vec<ConnectedDevice>, String> {
    let text = listing("xcrun", &["xctrace", "list", "devices"]).await?;
    Ok(parse_xctrace(&text))
}

/// Parse `xcrun xctrace list devices`: sections `== Devices ==`,
/// `== Devices Offline ==` and `== Simulators ==`. A phone's line is
/// `Name (OS version) (UDID)`; the Mac itself has no version.
fn parse_xctrace(text: &str) -> Vec<ConnectedDevice> {
    let mut section = None;
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("==") {
            section = match line {
                "== Devices ==" => Some(Readiness::Ready),
                "== Devices Offline ==" => Some(Readiness::Offline),
                _ => None,
            };
            continue;
        }
        let Some(readiness) = section else {
            continue;
        };
        let parsed = line.strip_suffix(')').and_then(|line| {
            let (rest, udid) = line.rsplit_once(" (")?;
            let (name, version) = rest.strip_suffix(')')?.rsplit_once(" (")?;
            Some((name, version, udid))
        });
        if let Some((name, version, udid)) = parsed {
            found.push(apple(
                DeviceKind::IosDevice,
                udid,
                name,
                format!("iOS {version}"),
                readiness,
            ));
        }
    }
    found
}

// ── Without a Mac ───────────────────────────────────────────────────────────

/// Lists Apple's USB devices (vendor 05AC) as `instance id|name`.
const USB_QUERY: &str = "Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | \
    Where-Object { $_.InstanceId -like 'USB\\VID_05AC&PID_12*' } | \
    ForEach-Object { $_.InstanceId + '|' + $_.FriendlyName }";

async fn usb_windows() -> Result<Vec<ConnectedDevice>, String> {
    let args = ["-NoProfile", "-NonInteractive", "-Command", USB_QUERY];
    Ok(parse_usb(&listing("powershell", &args).await?))
}

/// One device per `USB\VID_05AC&PID_12xx\<serial>|name` line; the lines of a
/// device's single interfaces (`&MI_`) repeat it.
fn parse_usb(text: &str) -> Vec<ConnectedDevice> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('|').next()?.trim().split('\\').skip(1);
            let (hardware, serial) = (parts.next()?, parts.next()?);
            if hardware.contains("&MI_") {
                return None;
            }
            let name = match hardware.rsplit("PID_").next() {
                Some("12AB") => "iPad",
                Some("12A8") => "iPhone",
                _ => "Apple device",
            };
            Some(usb_device(serial, name))
        })
        .collect()
}

fn usb_device(udid: &str, name: &str) -> ConnectedDevice {
    apple(
        DeviceKind::IosDevice,
        udid,
        name,
        "USB".to_owned(),
        Readiness::NeedsMac,
    )
}

async fn usb_libimobiledevice() -> Result<Vec<ConnectedDevice>, String> {
    let ids = listing("idevice_id", &["-l"]).await?;
    let mut found = Vec::new();
    for udid in ids.lines().map(str::trim).filter(|id| !id.is_empty()) {
        let name = listing("ideviceinfo", &["-u", udid, "-k", "DeviceName"])
            .await
            .unwrap_or_default();
        let name = match name.trim() {
            "" => "Apple device",
            name => name,
        };
        found.push(usb_device(udid, name));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booted_simulators_come_from_the_json_list() {
        let json = r#"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-18-0": [
            {"name": "iPhone 16", "udid": "AAAA", "state": "Booted"},
            {"name": "Off", "udid": "BBBB", "state": "Shutdown"}
        ], "com.apple.CoreSimulator.SimRuntime.watchOS-11-0": [
            {"name": "Watch", "udid": "CCCC", "state": "Booted"}
        ]}}"#;
        let found = parse_simulators(json);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "iPhone 16");
        assert_eq!(found[0].detail, "Simulator · iOS 18.0");
    }

    #[test]
    fn xctrace_lists_phones_not_the_mac_or_the_simulators() {
        let text = "\
== Devices ==
My Mac (AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE)
Sam's iPhone (17.2) (00008110-001234567890001E)

== Devices Offline ==
Old iPad (16.1) (00008020-000000000000001E)

== Simulators ==
iPhone 16 Simulator (18.0) (11111111-2222-3333-4444-555555555555)
";
        let found = parse_xctrace(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "Sam's iPhone");
        assert_eq!(
            found[0].serial.as_deref(),
            Some("00008110-001234567890001E")
        );
        assert_eq!(found[1].readiness, Readiness::Offline);
    }

    #[test]
    fn a_phone_on_usb_without_a_mac_is_listed_once_and_not_shippable() {
        let text = "\
USB\\VID_05AC&PID_12A8\\00008110001234567890001E|Apple Mobile Device USB Composite Device
USB\\VID_05AC&PID_12A8&MI_00\\6&1A2B&0&0000|Apple iPhone
";
        let found = parse_usb(text);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "iPhone");
        assert_eq!(found[0].readiness, Readiness::NeedsMac);
    }
}
