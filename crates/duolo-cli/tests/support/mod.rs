//! Isolation for real CLI hosts started by integration tests.

use std::io::Write;
use std::path::Path;

/// Each host probes hook versions on startup. Only launch agents explicitly supplied by the
/// fixture, even when the developer has every built-in CLI installed.
pub fn isolate_agents(home: &Path) {
    std::fs::create_dir_all(home).unwrap();
    let config = home.join("config.toml");
    let supplied = duolo_core::Config::load(&config).unwrap().agents;
    let missing = serde_json::to_string(&home.join("absent")).unwrap();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(config).unwrap();
    for plugin in duolo_engine::Registry::builtin().iter() {
        if !supplied.contains_key(plugin.id()) {
            writeln!(file, "\n[agents.{}]\ncommand = {missing}", plugin.id()).unwrap();
        }
    }
}
