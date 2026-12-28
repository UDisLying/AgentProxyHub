//! First-run source reader. Never calls a default-creating load path.
use crate::{
    adapters::mihomo::config_gen,
    adapters::storage::settings::{self, AppSettings},
    application::agents::{self, AgentConfig},
};
use std::{io, path::Path};

pub fn load(root: &Path) -> io::Result<(AppSettings, Vec<AgentConfig>)> {
    let settings = match settings::read_file(&root.join("settings.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let yaml = config_gen::read(root)?;
            AppSettings {
                subscription_url: config_gen::subscription(yaml.as_deref())?,
                auto_start_on_boot: crate::adapters::windows::autostart::is_enabled(),
                ..AppSettings::default()
            }
        }
        other => other?,
    };
    let agents = match agents::read_file(&root.join("agents.json")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => agents::defaults(),
        other => other?,
    };
    Ok((settings, agents))
}
