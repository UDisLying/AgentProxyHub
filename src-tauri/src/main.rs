#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() {
    agent_proxy_hub::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("AgentProxyHub requires Windows.");
}
