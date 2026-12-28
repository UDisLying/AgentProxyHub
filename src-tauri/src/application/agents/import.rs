use crate::{
    adapters::windows::discovery::{self as agent_detect, DetectedAgent},
    application::agents::{self, AgentConfig},
};
use aph_rules::agents::import::{classify, Identity, Match};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::Path};

#[derive(Serialize, Deserialize)]
pub struct Candidate {
    #[serde(flatten)]
    detected: DetectedAgent,
    status: String,
}

fn classify_candidate(item: &DetectedAgent, current: &[AgentConfig]) -> Match {
    classify(
        Identity {
            id: &item.id,
            path: &item.exe_path,
            uwp: item.is_uwp,
            package: &item.uwp_package_name,
            aumid: &item.uwp_aumid,
        },
        current.iter().map(|c| Identity {
            id: &c.id,
            path: &c.exe_path,
            uwp: c.is_uwp,
            package: &c.uwp_package_name,
            aumid: &c.uwp_aumid,
        }),
    )
}

pub fn scan(dir: &Path) -> io::Result<Vec<Candidate>> {
    let current = agents::read(dir)?;
    Ok(agent_detect::detect_agents()
        .into_iter()
        .map(|detected| {
            let status = match classify_candidate(&detected, &current) {
                Match::New => "new",
                Match::Configured => "configured",
                Match::Update => "update",
            }
            .to_owned();
            Candidate { detected, status }
        })
        .collect())
}

fn merge(item: DetectedAgent, current: &mut Vec<AgentConfig>) -> io::Result<()> {
    let existing = current.iter().position(|c| c.id == item.id);
    let mut cfg = AgentConfig {
        id: item.id,
        name: item.name,
        exe_path: item.exe_path,
        args: item.args,
        proxy_children: true,
        is_uwp: item.is_uwp,
        uwp_package_name: item.uwp_package_name,
        uwp_aumid: item.uwp_aumid,
        isolated_profile: item.isolated_profile,
    };
    if let Some(i) = existing {
        let old = &current[i];
        cfg.name = old.name.clone();
        cfg.args = old.args.clone();
        cfg.isolated_profile = old.isolated_profile.or(cfg.isolated_profile);
    }
    let cfg = agents::validate(cfg)?;
    if let Some(i) = existing {
        current[i] = cfg
    } else {
        current.push(cfg)
    }
    Ok(())
}

/// Never trust executable paths returned by the webview. Repeat discovery and compare the selection.
pub fn import(dir: &Path, selected: Vec<Candidate>) -> io::Result<()> {
    let detected = agent_detect::detect_agents();
    let _change = crate::application::config::lock()?;
    let mut current = agents::read(dir)?;
    let mut seen = HashSet::new();
    for candidate in selected {
        let item = candidate.detected;
        if !seen.insert(item.id.clone()) || !detected.contains(&item) {
            return Err(io::Error::other("检测结果已变化，请重新扫描。"));
        }
        if classify_candidate(&item, &current) != Match::Configured {
            merge(item, &mut current)?;
        }
    }
    agents::write(dir, &current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rescan_keeps_custom_name_args_and_isolation() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("chrome.exe");
        std::fs::write(&file, []).unwrap();
        let detected = DetectedAgent {
            id: "browser".into(),
            name: "Chrome".into(),
            exe_path: file.to_string_lossy().into_owned(),
            args: vec![],
            proxy_children: true,
            is_uwp: false,
            uwp_package_name: String::new(),
            uwp_aumid: String::new(),
            isolated_profile: Some(false),
            source: "fixture".into(),
        };
        let mut items = vec![];
        merge(detected.clone(), &mut items).unwrap();
        assert_eq!(items[0].isolated_profile, Some(false));
        items[0].name = "Work".into();
        items[0].args.push("--new-window".into());
        items[0].isolated_profile = Some(true);
        merge(detected, &mut items).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].args, ["--new-window"]);
        assert_eq!(items[0].name, "Work");
        assert_eq!(items[0].isolated_profile, Some(true));
    }
}
