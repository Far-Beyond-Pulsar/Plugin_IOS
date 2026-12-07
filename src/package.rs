//! The `.app` of an iOS game: signed for a simulator by anyone, for a phone
//! with the developer's identity and provisioning profile
//! ([`crate::settings`]).

use std::path::{Path, PathBuf};

use engine_fs::virtual_fs;
use platform_macos_api::bundle;
use pulsar_platforms::{PackageRequest, TargetPlatform};

use crate::settings::IosSettings;

/// An iOS app keeps everything at the top of the bundle.
const LAYOUT: bundle::Layout = bundle::Layout {
    programs: "",
    content: "",
    information: "",
};

const INFORMATION: &str = "\t<key>LSRequiresIPhoneOS</key>\n\t<true/>\n\
    \t<key>MinimumOSVersion</key>\n\t<string>15.0</string>\n\
    \t<key>UIDeviceFamily</key>\n\t<array>\n\t\t<integer>1</integer>\n\t\t<integer>2</integer>\n\t</array>\n\
    \t<key>UILaunchScreen</key>\n\t<dict/>\n";

pub(crate) async fn package(request: PackageRequest) -> Result<PathBuf, String> {
    let settings = IosSettings::from_project();
    let simulator = matches!(
        request.platform,
        TargetPlatform::IosAarch64Sim | TargetPlatform::IosX86_64
    );
    if !simulator && (settings.identity.is_empty() || settings.profile.is_empty()) {
        return Err(
            "An app for an iPhone or iPad is signed with your own identity: set Signing Identity \
             and Provisioning Profile in Project Settings, iOS"
                .to_owned(),
        );
    }
    let identifier = if settings.bundle_id.is_empty() {
        bundle::identifier(&request.game.name)
    } else {
        settings.bundle_id.clone()
    };
    let made = bundle::assemble(
        &request,
        &bundle::App {
            layout: LAYOUT,
            identifier: &identifier,
            information: INFORMATION,
        },
    )
    .await?;
    let (identity, entitlements) = if simulator {
        (bundle::AD_HOC.to_owned(), None)
    } else {
        let profile = request.project_root.join(&settings.profile);
        let embedded = made.app.join("embedded.mobileprovision");
        virtual_fs::copy(&profile, &embedded)
            .map_err(|error| format!("{}: {error}", profile.display()))?;
        let entitlements = entitlements(&profile, &request.output_dir).await?;
        (settings.identity.clone(), Some(entitlements))
    };
    for library in &made.libraries {
        bundle::sign(library, &identity, None).await?;
    }
    bundle::sign(&made.app, &identity, entitlements.as_deref()).await?;
    Ok(made.app)
}

/// What the provisioning profile lets the app do, as `codesign` reads it.
async fn entitlements(profile: &Path, folder: &Path) -> Result<PathBuf, String> {
    let whole = folder.join("profile.plist");
    let made = folder.join("entitlements.plist");
    let (profile, whole_path, made_path) = (
        profile.to_string_lossy().into_owned(),
        whole.to_string_lossy().into_owned(),
        made.to_string_lossy().into_owned(),
    );
    bundle::run(
        "security",
        &["cms", "-D", "-i", &profile, "-o", &whole_path],
    )
    .await?;
    let args = [
        "-extract",
        "Entitlements",
        "xml1",
        "-o",
        &made_path,
        &whole_path,
    ];
    bundle::run("plutil", &args).await?;
    Ok(made)
}
