//! The tokens this host's agents used, for the desktop's token page and phones (`duolo_agent::tokens`).

use std::collections::HashMap;
use std::time::SystemTime;

use duolo_core::tokens::TokenReport;

use crate::HostState;

/// The last `days` days, the days starting `offset` minutes from UTC, with the agents' names and colors. Takes the
/// engine's lock only to look up where the agents keep their sessions: the reading is done without it.
pub fn report(host: &HostState, days: u32, offset: i32) -> TokenReport {
    let (sources, names) = {
        let engine = host.engine();
        let names: HashMap<String, (String, Option<String>)> = engine
            .agents()
            .iter()
            .map(|p| (p.id().to_string(), (p.name().to_string(), p.icon_color().map(str::to_string))))
            .collect();
        (engine.token_sources(), names)
    };
    let mut report = host.tokens.report(&sources, days, offset, SystemTime::now());
    for agent in &mut report.agents {
        if let Some((name, color)) = names.get(&agent.agent) {
            agent.name = name.clone();
            agent.color = color.clone();
        }
    }
    report
}
