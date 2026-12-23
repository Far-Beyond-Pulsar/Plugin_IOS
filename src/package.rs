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

/// The oldest iOS a game is made for, unless `IPHONEOS_DEPLOYMENT_TARGET`
/// says otherwise.
const DEPLOYMENT_TARGET: &str = "15.0";
pub(crate) const DEPLOYMENT_VARIABLE: &str = "IPHONEOS_DEPLOYMENT_TARGET";

/// What the program is built for and the app says it needs: one value, so that
/// the two agree.
pub(crate) fn deployment_target() -> String {
    std::env::var(DEPLOYMENT_VARIABLE)
        .ok()
        .filter(|version| {
            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
        })
        .unwrap_or_else(|| DEPLOYMENT_TARGET.to_owned())
}

fn information(minimum: &str) -> String {
    format!(
        "\t<key>LSRequiresIPhoneOS</key>\n\t<true/>\n\
         \t<key>MinimumOSVersion</key>\n\t<string>{minimum}</string>\n\
         \t<key>UIDeviceFamily</key>\n\t<array>\n\t\t<integer>1</integer>\n\t\t<integer>2</integer>\n\t</array>\n\
         \t<key>UILaunchScreen</key>\n\t<dict/>\n"
    )
}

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
            information: &information(&deployment_target()),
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
        let entitlements = entitlements(&profile, &request.output_dir, &identifier).await?;
        (settings.identity.clone(), Some(entitlements))
    };
    for library in &made.libraries {
        bundle::sign(library, &identity, None).await?;
    }
    bundle::sign(&made.app, &identity, entitlements.as_deref()).await?;
    Ok(made.app)
}

/// What the provisioning profile lets the app `identifier` do, as `codesign`
/// reads it.
async fn entitlements(profile: &Path, folder: &Path, identifier: &str) -> Result<PathBuf, String> {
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
    let text = virtual_fs::read_to_string(&made)
        .map_err(|error| format!("{}: {error}", made.display()))?;
    let text = entitlements_for(&text, identifier)?;
    virtual_fs::write_file(&made, text.as_bytes())
        .map_err(|error| format!("{}: {error}", made.display()))?;
    Ok(made)
}

/// A profile's entitlements as the app `identifier` is signed with them. A
/// wildcard profile says `TEAM.*` (or `TEAM.com.studio.*`), which a device
/// does not accept in an app: the app's own identifier takes its place. A
/// profile for another app is refused here, before the device refuses it.
fn entitlements_for(xml: &str, identifier: &str) -> Result<String, String> {
    let value = xml
        .split_once("<key>application-identifier</key>")
        .and_then(|(_, after)| after.split_once("<string>"))
        .and_then(|(_, after)| after.split_once("</string>"))
        .map(|(value, _)| value);
    let Some((value, (team, app))) = value.and_then(|value| Some((value, value.split_once('.')?)))
    else {
        return Ok(xml.to_owned());
    };
    let covered = match app.strip_suffix('*') {
        Some(start) => identifier.starts_with(start),
        None => app == identifier,
    };
    if !covered {
        return Err(format!(
            "The provisioning profile is for the app {app}, not {identifier}: set Bundle \
             Identifier in Project Settings, iOS, or use another profile"
        ));
    }
    Ok(xml.replace(
        &format!("<string>{value}</string>"),
        &format!("<string>{team}.{identifier}</string>"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(app: &str) -> String {
        format!(
            "<dict>\n\t<key>application-identifier</key>\n\t<string>{app}</string>\n\
             \t<key>keychain-access-groups</key>\n\t<array>\n\t\t<string>{app}</string>\n\
             \t\t<string>com.apple.token</string>\n\t</array>\n</dict>\n"
        )
    }

    #[test]
    fn a_wildcard_profile_signs_the_app_by_its_own_identifier() {
        for wildcard in ["TEAMID.*", "TEAMID.com.studio.*"] {
            let made = entitlements_for(&profile(wildcard), "com.studio.game").unwrap();
            assert_eq!(made, profile("TEAMID.com.studio.game"));
        }
    }

    #[test]
    fn a_profile_for_another_app_is_refused() {
        for other in ["TEAMID.com.other.app", "TEAMID.com.other.*"] {
            let why = entitlements_for(&profile(other), "com.studio.game").unwrap_err();
            assert!(why.contains("com.studio.game"), "{why}");
        }
        let own = profile("TEAMID.com.studio.game");
        assert_eq!(entitlements_for(&own, "com.studio.game").unwrap(), own);
    }

    #[test]
    fn the_app_says_the_version_it_is_built_for() {
        assert!(information("16.4").contains("<string>16.4</string>"));
    }
}
