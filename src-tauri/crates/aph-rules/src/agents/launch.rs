use super::catalog::{behavior, Behavior};
const CHROMIUM_BYPASS_LIST: &str = "localhost;127.0.0.1;[::1];<local>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchMode {
    Browser,
    Packaged,
    ProxyLane,
}

pub struct TargetFacts<'a> {
    pub file: &'a str,
    pub identity: &'a str,
    pub packaged: bool,
    pub isolated: bool,
}
#[derive(Debug)]
pub struct LaunchPlan {
    pub mode: LaunchMode,
    pub check_conflicts: bool,
    pub create_profile: bool,
    pub proxy_override: bool,
    pub args: Vec<String>,
}
fn has_user_data_dir_arg(args: &[String]) -> bool {
    args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower == "--user-data-dir" || lower.starts_with("--user-data-dir=")
    })
}

fn has_quic_override(args: &[String]) -> bool {
    args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower == "--disable-quic" || lower == "--enable-quic"
    })
}

pub fn plan_launch(
    target: TargetFacts<'_>,
    configured: &[String],
    proxy_url: &str,
    profile: &str,
) -> LaunchPlan {
    let kinds = [behavior(target.file), behavior(target.identity)];
    let browser = kinds.contains(&Behavior::Browser);
    let explicit = has_user_data_dir_arg(configured);
    let create_profile = browser && target.isolated && !explicit;
    let mode = if target.packaged {
        LaunchMode::Packaged
    } else if browser {
        LaunchMode::Browser
    } else {
        LaunchMode::ProxyLane
    };
    let check_conflicts = !(explicit || create_profile || kinds[1] == Behavior::Shell);
    let mut args = Vec::new();
    let proxy_override = configured.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower == "--no-proxy-server"
            || lower == "--proxy-auto-detect"
            || lower == "--proxy-server"
            || lower.starts_with("--proxy-server=")
            || lower == "--proxy-pac-url"
            || lower.starts_with("--proxy-pac-url=")
    });
    if browser || kinds.contains(&Behavior::Chromium) {
        let has_bypass_override = configured.iter().any(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower == "--proxy-bypass-list" || lower.starts_with("--proxy-bypass-list=")
        });
        if !proxy_override {
            args.push(format!("--proxy-server={proxy_url}"));
            if !has_bypass_override {
                args.push(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}"));
            }
        }
        if browser && !has_quic_override(configured) {
            args.push(String::from("--disable-quic"));
        }
        if create_profile {
            args.push(format!("--user-data-dir={}", profile));
            if !configured
                .iter()
                .any(|a| a.eq_ignore_ascii_case("--no-first-run"))
            {
                args.push(String::from("--no-first-run"));
            }
            if !configured
                .iter()
                .any(|a| a.eq_ignore_ascii_case("--no-default-browser-check"))
            {
                args.push(String::from("--no-default-browser-check"));
            }
        }
    } else if kinds.contains(&Behavior::Gemini) && !has_quic_override(configured) {
        // Gemini rejects Chromium proxy flags (--proxy-server) but allows --disable-quic,
        // preventing UDP/443 QUIC stalls when proxied through ProxyLane.
        args.push(String::from("--disable-quic"));
    }
    args.extend_from_slice(configured);
    LaunchPlan {
        mode,
        check_conflicts,
        create_profile,
        proxy_override,
        args,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(name: &str, args: &[&str], packaged: bool) -> LaunchPlan {
        plan_launch(
            TargetFacts {
                file: name,
                identity: name,
                packaged,
                isolated: false,
            },
            &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(),
            "http://127.0.0.1:10818",
            "profile",
        )
    }

    #[test]
    fn gemini_never_inherits_chromium_proxy_switches() {
        let p = plan("GeMiNi.exe", &[], false);
        assert_eq!(p.mode, LaunchMode::ProxyLane);
        assert_eq!(p.args, ["--disable-quic"]);
        assert_eq!(
            plan("gemini.exe", &["--enable-quic"], false).args,
            ["--enable-quic"]
        );
    }

    #[test]
    fn special_cases_do_not_change_user_intent() {
        let c = plan(
            "chrome.exe",
            &[
                "--user-data-dir=abc",
                "--proxy-server=mine",
                "--enable-quic",
            ],
            false,
        );
        assert_eq!(c.mode, LaunchMode::Browser);
        assert_eq!(c.args.len(), 3);
        assert!(!c.check_conflicts && !c.create_profile && c.proxy_override);
        assert_eq!(plan("msedge.exe", &[], true).mode, LaunchMode::Packaged);
        assert!(plan("cursor.exe", &[], false).args[0].starts_with("--proxy-server="));
        assert!(!plan("pwsh.exe", &[], false).check_conflicts);
        assert!(plan("unknown.exe", &[], false).args.is_empty());
    }

    fn build_target_args(
        target: &str,
        identity: &str,
        args: &[String],
        url: &str,
        profile: Option<&str>,
    ) -> Vec<String> {
        plan_launch(
            TargetFacts {
                file: target,
                identity,
                isolated: profile.is_some(),
                packaged: false,
            },
            args,
            url,
            profile.unwrap_or_default(),
        )
        .args
    }
    fn is_multi_instance_shell(name: &str) -> bool {
        !plan(name, &[], false).check_conflicts
    }

    #[test]
    fn shell_executables_allow_multiple_instances_while_gui_apps_do_not() {
        assert!(is_multi_instance_shell("powershell.exe"));
        assert!(is_multi_instance_shell("pwsh.exe"));
        assert!(!is_multi_instance_shell("ChatGPT.exe"));
        assert!(!is_multi_instance_shell("chrome.exe"));
    }

    #[test]
    fn injects_chromium_proxy_and_isolated_browser_profile_flags() {
        let chrome = "chrome.exe";
        let profile_dir = r"C:\Data\browser-profiles\google-chrome";
        let args = build_target_args(
            chrome,
            chrome,
            &[],
            "http://127.0.0.1:10818",
            Some(profile_dir),
        );
        assert_eq!(
            args,
            vec![
                String::from("--proxy-server=http://127.0.0.1:10818"),
                String::from(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}")),
                String::from("--disable-quic"),
                String::from(r"--user-data-dir=C:\Data\browser-profiles\google-chrome"),
                String::from("--no-first-run"),
                String::from("--no-default-browser-check"),
            ]
        );

        let agy = "Antigravity.exe";
        let agy_args = build_target_args(
            agy,
            agy,
            &["--disable-quic".into()],
            "http://127.0.0.1:10818",
            None,
        );
        assert_eq!(
            agy_args,
            vec![
                String::from("--proxy-server=http://127.0.0.1:10818"),
                String::from(format!("--proxy-bypass-list={CHROMIUM_BYPASS_LIST}")),
                String::from("--disable-quic"),
            ]
        );
    }

    #[test]
    fn gemini_uses_proxylane_with_disable_quic_and_without_proxy_switches() {
        let launcher = "Gemini.exe";
        let app = "Gemini.exe";
        for path in [launcher, app] {
            assert_eq!(
                build_target_args(path, path, &[], "http://127.0.0.1:10818", None),
                vec![String::from("--disable-quic")]
            );
            assert_eq!(
                build_target_args(
                    path,
                    path,
                    &["--enable-quic".into()],
                    "http://127.0.0.1:10818",
                    None,
                ),
                vec![String::from("--enable-quic")]
            );
        }
    }

    #[test]
    fn profiles_are_opt_in() {
        assert!(!plan("chrome.exe", &[], false).create_profile);
        let p = plan_launch(
            TargetFacts {
                file: "chrome.exe",
                identity: "chrome.exe",
                isolated: true,
                packaged: false,
            },
            &[],
            "url",
            "dir",
        );
        assert!(p.create_profile && !p.check_conflicts);
    }
}
