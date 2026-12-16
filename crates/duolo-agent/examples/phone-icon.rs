//! Prints the agents' icons as the phone apps draw them (`duolo_agent::icon`), for
//! `mobile/scripts/gen-agent-icons.mjs`: `cargo run -q -p duolo-agent --example phone-icon -- <dir>` reads each
//! `<dir>/<id>/icon.svg` and prints a JSON object of id → icon, null for one the phones couldn't draw alike.

fn main() {
    let dir = std::env::args().nth(1).expect("usage: phone-icon <agents dir>");
    let mut icons = serde_json::Map::new();
    let mut ids: Vec<_> = std::fs::read_dir(&dir).expect("readable").flatten().map(|e| e.file_name()).collect();
    ids.sort();
    for id in ids {
        let id = id.to_string_lossy().into_owned();
        let Ok(svg) = std::fs::read_to_string(std::path::Path::new(&dir).join(&id).join("icon.svg")) else { continue };
        icons.insert(id.clone(), serde_json::to_value(duolo_agent::icon::shapes(&id, &svg)).expect("serializes"));
    }
    println!("{}", serde_json::Value::Object(icons));
}
