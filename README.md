# iOS

Build your Pulsar game for iPhones and iPads. The plugin checks Xcode, packages the game as an app, and installs and starts it on devices and simulators.

## Getting started

1. Open your project in the Pulsar editor.
2. Open the arrow beside the build button, choose **Edit Configurations...** and select the iOS platform.
3. Choose a device or simulator, then build and run.

## What you need

- [Pulsar-Native](https://github.com/Far-Beyond-Pulsar/Pulsar-Native). The plugin comes with its source (`plugins/vendor/platform_ios`), so there is nothing else to download. It is on by default. To turn it off for a project, add `"pulsar.platform_ios" = false` under `[plugins]` in the project's `Pulsar.toml`.
- A Mac. iOS builds only there.
- Xcode (from the App Store) and the Rust target for the device or simulator.
- The macOS plugin (`pulsar.platform_macos`), which is also on by default.

iOS support is **experimental**: expect it to fail, and test on a real device early.

## For developers

`pulsar.platform_ios` is a target platform plugin. Pulsar-Native vendors this repository as a git submodule at `plugins/vendor/platform_ios`. It builds only inside a Pulsar-Native checkout.
