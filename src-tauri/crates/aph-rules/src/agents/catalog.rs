//! One entry per built-in type. A template is not necessarily discoverable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Behavior {
    Browser,
    Chromium,
    Gemini,
    Shell,
    Default,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Probe {
    Codex,
    Antigravity,
    Claude,
    ClaudeCli,
    CodexCli,
    Ide(&'static str),
    Trae,
    ChatGpt,
    Gemini,
    Chrome,
    None,
}
#[derive(Debug)]
pub struct ClientDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub probe: Probe,
    pub executables: &'static [&'static str],
    pub behavior: Behavior,
    pub template_order: Option<u8>,
}
use Behavior::*;
const fn client(
    id: &'static str,
    name: &'static str,
    probe: Probe,
    executables: &'static [&'static str],
    behavior: Behavior,
    template_order: Option<u8>,
) -> ClientDefinition {
    ClientDefinition {
        id,
        name,
        probe,
        executables,
        behavior,
        template_order,
    }
}
pub const CLIENTS: &[ClientDefinition] = &[
    client(
        "codex-desktop",
        "Codex Desktop",
        Probe::Codex,
        &[],
        Default,
        Some(2),
    ),
    client(
        "antigravity",
        "Antigravity IDE",
        Probe::Antigravity,
        &["antigravity.exe"],
        Chromium,
        Some(0),
    ),
    client(
        "claude-desktop",
        "Claude Desktop",
        Probe::Claude,
        &["claude.exe"],
        Chromium,
        Some(1),
    ),
    client(
        "claude-code",
        "Claude Code (CLI)",
        Probe::ClaudeCli,
        &[],
        Default,
        None,
    ),
    client(
        "codex-cli",
        "Codex CLI",
        Probe::CodexCli,
        &[],
        Default,
        None,
    ),
    client(
        "cursor",
        "Cursor",
        Probe::Ide("cursor"),
        &["Cursor.exe"],
        Chromium,
        None,
    ),
    client(
        "windsurf",
        "Windsurf",
        Probe::Ide("Windsurf"),
        &["Windsurf.exe"],
        Chromium,
        None,
    ),
    client(
        "trae",
        "Trae",
        Probe::Trae,
        &["trae.exe", "trae cn.exe"],
        Chromium,
        None,
    ),
    client(
        "kiro",
        "Kiro",
        Probe::Ide("Kiro"),
        &["Kiro.exe"],
        Chromium,
        None,
    ),
    client(
        "chatgpt-desktop",
        "ChatGPT Desktop",
        Probe::ChatGpt,
        &["chatgpt.exe", "chatgpt-desktop.exe"],
        Chromium,
        None,
    ),
    client(
        "gemini-desktop",
        "Gemini",
        Probe::Gemini,
        &["gemini.exe"],
        Gemini,
        Some(3),
    ),
    client(
        "google-chrome",
        "Google Chrome",
        Probe::Chrome,
        &["chrome.exe"],
        Browser,
        Some(4),
    ),
    client(
        "powershell-agent",
        "AI CLI 终端 (PowerShell)",
        Probe::None,
        &[
            "powershell.exe",
            "cmd.exe",
            "pwsh.exe",
            "wt.exe",
            "windowsterminal.exe",
        ],
        Shell,
        Some(5),
    ),
    client(
        "browser",
        "Browser",
        Probe::None,
        &["msedge.exe", "brave.exe"],
        Browser,
        None,
    ),
    client(
        "vscode",
        "VS Code",
        Probe::None,
        &["code.exe"],
        Chromium,
        None,
    ),
];

pub fn behavior(file: &str) -> Behavior {
    CLIENTS
        .iter()
        .find(|c| {
            c.executables
                .iter()
                .any(|name| name.eq_ignore_ascii_case(file))
        })
        .map_or(Default, |c| c.behavior)
}

pub fn templates() -> Vec<&'static ClientDefinition> {
    let mut items: Vec<_> = CLIENTS
        .iter()
        .filter(|c| c.template_order.is_some())
        .collect();
    items.sort_by_key(|c| c.template_order);
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_template_and_detection_sets() {
        assert_eq!(
            templates().iter().map(|c| c.id).collect::<Vec<_>>(),
            [
                "antigravity",
                "claude-desktop",
                "codex-desktop",
                "gemini-desktop",
                "google-chrome",
                "powershell-agent"
            ]
        );
        assert_eq!(
            CLIENTS.iter().filter(|c| c.probe != Probe::None).count(),
            12
        );
        for (i, c) in CLIENTS.iter().enumerate() {
            assert!(!CLIENTS[..i].iter().any(|other| other.id == c.id));
            for exe in c.executables {
                assert_eq!(behavior(exe), c.behavior);
            }
        }
    }
}
