//! The project settings of iOS apps (`project.ios`).

use engine_state::settings::{
    ConfigManager, ConfigValue, FieldType, NamespaceSchema, SchemaEntry, global_config,
};

const NAMESPACE: &str = "project";
const OWNER: &str = "ios";
const BUNDLE_ID: &str = "bundle_id";
const IDENTITY: &str = "signing_identity";
const PROFILE: &str = "provisioning_profile";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IosSettings {
    /// Empty: one made from the game's name.
    pub bundle_id: String,
    pub identity: String,
    /// A path, relative to the project.
    pub profile: String,
}

impl IosSettings {
    pub(crate) fn from_project() -> Self {
        Self::from_config(global_config())
    }

    fn from_config(config: &ConfigManager) -> Self {
        let text = |key: &str| {
            config
                .get(NAMESPACE, OWNER, key)
                .ok()
                .and_then(|value| value.as_str().ok().map(|value| value.trim().to_owned()))
                .unwrap_or_default()
        };
        Self {
            bundle_id: text(BUNDLE_ID),
            identity: text(IDENTITY),
            profile: text(PROFILE),
        }
    }
}

pub(crate) fn register(config: &'static ConfigManager) {
    let text = |description: &str, label: &str, placeholder: &str| {
        SchemaEntry::new(description.to_owned(), ConfigValue::String(String::new()))
            .label(label)
            .page("App")
            .field_type(FieldType::TextInput {
                placeholder: Some(placeholder.to_owned()),
                multiline: false,
            })
    };
    let schema = NamespaceSchema::new("iOS", "How the game is packaged as an iOS app")
        .setting(
            BUNDLE_ID,
            text(
                "The app's bundle identifier. Empty: one made from the game's name",
                "Bundle Identifier",
                "com.studio.game",
            ),
        )
        .setting(
            IDENTITY,
            text(
                "The certificate that signs the app for a phone or tablet \
                 (`security find-identity -v -p codesigning`). Simulators need none",
                "Signing Identity",
                "Apple Development: name (team)",
            ),
        )
        .setting(
            PROFILE,
            text(
                "The provisioning profile for a phone or tablet, relative to the project",
                "Provisioning Profile",
                "signing/game.mobileprovision",
            ),
        );
    let _ = config.register(NAMESPACE, OWNER, schema);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_that_says_nothing_signs_for_simulators_only() {
        let config: &'static ConfigManager = Box::leak(Box::new(ConfigManager::new()));
        register(config);
        assert_eq!(IosSettings::from_config(config), IosSettings::default());
    }
}
