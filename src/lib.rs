//! The `pulsar.platform_ios` plugin: iOS as a build target.
//!
//! `platform_macos_api` checks that Xcode and the Rust target are there (iOS
//! builds only on a Mac); [`devices`] lists iPhones, iPads and simulators;
//! [`package`] makes a build an `.app`, and [`ship`] installs and starts it.

// The settings' text, in the Interface Language (`locales/`).
rust_i18n::i18n!("locales", fallback = "en");

mod devices;
mod package;
mod settings;
mod ship;

use pulsar_platforms::{BuildSettings, PlatformFamily, PlatformSupport, TargetPlatform};

pulsar_plugins::installed!("pulsar-plugin.toml", build);

/// A game here is a program of its own.
const ENTRY: pulsar_platforms::entry::Entry = pulsar_platforms::entry::Entry {
    platform: "ios",
    kind: pulsar_platforms::entry::EntryKind::Program,
    attributes: "",
    main: pulsar_platforms::entry::standalone_main,
};

pub fn build(p: &mut pulsar_plugins::PluginBuilder) {
    // Text registered in English, translated where shown (`locales/`).
    pulsar_plugins::translations!(p);
    p.add(pulsar_plugins::PluginIcon {
        origin: p.origin(),
        format: pulsar_plugins::IconFormat::Svg,
        bytes: include_bytes!("../icon.svg"),
    });
    p.add(pulsar_settings::project::ProjectSettingsRegistration {
        origin: p.origin(),
        name: "ios.settings",
        register: settings::register,
    });
    p.add(PlatformSupport {
        origin: p.origin(),
        id: "ios",
        label: "iOS",
        handles,
        requirements: platform_macos_api::xcode::requirements,
        // Without it rustc and the C compiler each build for their own
        // default, not for what the app says it needs.
        build_settings: |_| {
            Ok(BuildSettings {
                env: vec![(
                    package::DEPLOYMENT_VARIABLE.to_owned(),
                    package::deployment_target(),
                )],
            })
        },
        devices: Some(|| Box::pin(devices::scan())),
        prepare: Some(|context| pulsar_platforms::entry::prepare(context, &ENTRY)),
        package: Some(|request| Box::pin(package::package(request))),
        ship: Some(|shipment| Box::pin(ship::ship(shipment))),
    });
}

fn handles(platform: TargetPlatform) -> bool {
    platform.family() == PlatformFamily::Ios
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_handles_ios_and_nothing_else() {
        assert!(handles(TargetPlatform::IosAarch64Sim));
        assert!(!handles(TargetPlatform::MacOsAarch64));
    }
}

#[cfg(feature = "dll")]
plugin_editor_api::export_library_plugin!();
