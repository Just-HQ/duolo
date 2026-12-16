//! ReadmeX's community in Duolo (docs/readmex-community.md): a built-in plugin. Its window
//! (`app/src/plugins/community/`) is docked at the right of the main window and shows one community's group chat
//! and ReadmeX's AI headlines; this side talks to ReadmeX ([`readmex`]) and keeps the sign-in: the session cookie
//! in the system's credential store, never shown to the window. Every command is a job: it waits on the network.

pub const PLUGIN_ID: &str = "duolo.community";

mod readmex;

use std::sync::{Arc, Mutex, OnceLock};

use base64::Engine;
use duolo_plugin_api::protocol::{
    method, CommandRunParams, ErrorCode, InitializeResult, SecretSetParams, SecretValue, StorageKey, StorageSetParams,
    StorageValue,
};
use duolo_plugin_api::{HostApi, HostApiExt, Job, NativeEntry, NativePlugin, PluginError};
use readmex::{Failure, Jar, Method};
use serde_json::{json, Value};

const COMMANDS: &[&str] = &[
    "status",
    "signIn",
    "signOut",
    "setCommunity",
    "room",
    "join",
    "messages",
    "send",
    "delete",
    "read",
    "attachment",
    "headlines",
];
/// The community whose group the window shows until the user picks another.
const DEFAULT_COMMUNITY: &str = "duolo";
const SESSION_KEY: &str = "session";
const COMMUNITY_KEY: &str = "community";
/// ReadmeX's chat messages are at most this long.
const MAX_BODY_CHARS: usize = 4000;

/// The plugin's code, for the host.
pub fn entry() -> NativeEntry {
    NativeEntry { id: PLUGIN_ID.into(), manifest: None, make: Arc::new(|| Box::new(Community::default())) }
}

#[derive(Default)]
struct Community {
    shared: Arc<Shared>,
}

/// What the jobs share: the host, and the session once read from the credential store.
#[derive(Default)]
struct Shared {
    host: OnceLock<Arc<dyn HostApi>>,
    /// `None` until read.
    jar: Mutex<Option<Jar>>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl NativePlugin for Community {
    fn activate(&mut self, host: Arc<dyn HostApi>) -> Result<InitializeResult, PluginError> {
        let _ = self.shared.host.set(host);
        Ok(InitializeResult {
            commands: COMMANDS.iter().map(|c| c.to_string()).collect(),
            hooks: vec![],
            events: vec![],
        })
    }

    fn command_job(&mut self, params: &CommandRunParams) -> Option<Job> {
        let shared = self.shared.clone();
        let command = params.command.clone();
        let args = params.args.first().cloned().unwrap_or_else(|| "{}".into());
        Some(Box::new(move || {
            let args: Value = serde_json::from_str(&args).map_err(|e| invalid(e.to_string()))?;
            shared.run(&command, &args)
        }))
    }
}

fn invalid(detail: impl Into<String>) -> PluginError {
    PluginError::new(ErrorCode::InvalidParams, detail)
}

fn failed(failure: Failure) -> PluginError {
    PluginError::new(ErrorCode::CommandFailed, failure.message())
}

impl Shared {
    fn host(&self) -> Result<&Arc<dyn HostApi>, PluginError> {
        self.host.get().ok_or_else(|| PluginError::new(ErrorCode::Busy, "not started"))
    }

    fn run(&self, command: &str, args: &Value) -> Result<Value, PluginError> {
        let text = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let seq = |name: &str| args.get(name).and_then(Value::as_u64);
        match command {
            "status" => self.status(),
            "signIn" => self.sign_in(&text("email"), args.get("password").and_then(Value::as_str).unwrap_or_default()),
            "signOut" => self.sign_out(),
            "setCommunity" => self.set_community(&text("community")),
            "room" => self.room(),
            "join" => {
                let slug = self.community()?;
                self.call(
                    Method::Post,
                    &format!("/api/communities/{slug}/membership"),
                    Some(&json!({ "active": true })),
                )?;
                Ok(Value::Null)
            }
            "messages" => {
                let room = uuid(&text("room"))?;
                let query = match (seq("after"), seq("before")) {
                    (Some(after), _) => format!("?after={after}"),
                    (None, Some(before)) => format!("?before={before}"),
                    (None, None) => String::new(),
                };
                let page = self.call(Method::Get, &format!("/api/chat/rooms/{room}/messages{query}"), None)?;
                Ok(messages(&page))
            }
            "send" => {
                let room = uuid(&text("room"))?;
                let body = text("body");
                if body.is_empty() || body.chars().count() > MAX_BODY_CHARS {
                    return Err(invalid("the message is empty or too long"));
                }
                let mut message =
                    json!({ "body": body, "clientId": uuid(&text("clientId"))?, "lang": readmex::lang() });
                if let Some(reply) = args.get("replyTo").and_then(Value::as_str) {
                    message["replyTo"] = json!(uuid(reply)?);
                }
                let sent = self.call(Method::Post, &format!("/api/chat/rooms/{room}/messages"), Some(&message))?;
                Ok(json!({ "id": sent.get("id"), "seq": sent.get("seq") }))
            }
            "delete" => {
                let id = uuid(&text("id"))?;
                self.call(Method::Post, &format!("/api/chat/messages/{id}"), Some(&json!({ "action": "delete" })))?;
                Ok(Value::Null)
            }
            "read" => {
                let room = uuid(&text("room"))?;
                let seq = seq("seq").ok_or_else(|| invalid("no seq"))?;
                // Only for someone signed in; reading as a guest marks nothing.
                if self.jar()?.is_empty() {
                    return Ok(Value::Null);
                }
                self.call(Method::Post, &format!("/api/chat/rooms/{room}/read"), Some(&json!({ "seq": seq })))?;
                Ok(Value::Null)
            }
            "attachment" => {
                let id = uuid(&text("id"))?;
                let jar = self.jar()?;
                let (mime, bytes) = readmex::image(&format!("/api/chat/attachments/{id}"), &jar).map_err(failed)?;
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                Ok(json!({ "url": format!("data:{mime};base64,{data}") }))
            }
            "headlines" => {
                let body = json!({ "scope": "all", "includeHeadlines": true });
                let feed = self.call(Method::Post, "/api/home-feed", Some(&body))?;
                Ok(headlines(&feed))
            }
            other => Err(PluginError::new(ErrorCode::UnknownMethod, other)),
        }
    }

    /// `{ user, community, origin }`: who is signed in (`null` for no one), the community shown, ReadmeX's site.
    fn status(&self) -> Result<Value, PluginError> {
        let community = self.community()?;
        let user = if self.jar()?.is_empty() { Value::Null } else { self.user()? };
        Ok(json!({ "user": user, "community": community, "origin": readmex::ORIGIN }))
    }

    /// The signed-in user as the window shows them; `null`, and the session forgotten, when ReadmeX doesn't know
    /// the session any more.
    fn user(&self) -> Result<Value, PluginError> {
        let boot = match self.call(Method::Get, "/api/mobile/v1/bootstrap", None) {
            Ok(boot) => boot,
            // The session ended ([`Shared::call`] forgot it): signed out now.
            Err(_) if self.jar()?.is_empty() => return Ok(Value::Null),
            Err(err) => return Err(err),
        };
        let user = boot.get("user").filter(|u| u.is_object());
        let Some(user) = user else {
            self.forget()?;
            return Ok(Value::Null);
        };
        Ok(json!({
            "username": user.get("username"),
            "displayName": user.get("displayName"),
            "avatarUrl": user.get("avatarUrl"),
        }))
    }

    fn sign_in(&self, email: &str, password: &str) -> Result<Value, PluginError> {
        if email.is_empty() || password.is_empty() {
            return Err(invalid("no email or password"));
        }
        // A fresh session: whatever was kept before is dropped.
        self.forget()?;
        let body = json!({ "email": email, "password": password, "rememberMe": true });
        let answer =
            readmex::request(Method::Post, "/api/auth/sign-in/email", Some(&body), &Jar::default()).map_err(failed)?;
        let mut jar = Jar::default();
        for cookie in &answer.set_cookies {
            jar.set(cookie);
        }
        if jar.is_empty() {
            return Err(failed(Failure::Network("no session in the answer".into())));
        }
        self.keep(jar)?;
        self.status()
    }

    fn sign_out(&self) -> Result<Value, PluginError> {
        if !self.jar()?.is_empty() {
            // Ended on ReadmeX too, when it can be reached; forgotten here either way.
            let _ = self.call(Method::Post, "/api/auth/sign-out", Some(&json!({})));
        }
        self.forget()?;
        self.status()
    }

    fn set_community(&self, slug: &str) -> Result<Value, PluginError> {
        let slug = slug.to_ascii_lowercase();
        if !valid_slug(&slug) {
            return Err(PluginError::new(ErrorCode::CommandFailed, duolo_core::t("community.error.badName")));
        }
        let params = StorageSetParams { key: COMMUNITY_KEY.into(), value: json!(slug) };
        self.host()?.call_as::<Value>(method::STORAGE_SET, params)?;
        self.status()
    }

    /// The community shown: the user's choice, or Duolo's own.
    fn community(&self) -> Result<String, PluginError> {
        let saved: StorageValue =
            self.host()?.call_as(method::STORAGE_GET, StorageKey { key: COMMUNITY_KEY.into() })?;
        Ok(saved.value.as_str().filter(|s| valid_slug(s)).unwrap_or(DEFAULT_COMMUNITY).to_string())
    }

    /// The community's group: `{ room: {id, title}, community: {slug, name, iconUrl, members, joined} }`.
    fn room(&self) -> Result<Value, PluginError> {
        let slug = self.community()?;
        // Its page is "not found" for a community that isn't there, or isn't public.
        let detail = match self.fetch(Method::Get, &format!("/api/mobile/v1/communities/{slug}"), None) {
            Err(Failure::Refused { status: 404, .. }) => return Err(failed(Failure::NoCommunity)),
            other => other.map_err(failed)?,
        };
        let community = detail.get("community").cloned().unwrap_or_default();
        let opened = self.call(Method::Post, "/api/chat/rooms", Some(&json!({ "kind": "community", "ref": slug })))?;
        let room = opened.get("room").cloned().unwrap_or_default();
        if room.get("id").and_then(Value::as_str).is_none() {
            return Err(failed(Failure::Network("no room in the answer".into())));
        }
        Ok(json!({
            "room": { "id": room.get("id"), "title": room.get("title") },
            "community": {
                "slug": slug,
                "name": community.get("name"),
                "iconUrl": community.get("iconUrl"),
                "members": community.get("members"),
                "joined": community.get("joined").and_then(Value::as_bool).unwrap_or(false),
            },
        }))
    }

    /// A request with the session, which follows the cookies ReadmeX sets; one ReadmeX no longer knows is
    /// forgotten.
    fn call(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, PluginError> {
        self.fetch(method, path, body).map_err(failed)
    }

    fn fetch(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, Failure> {
        let jar = self.jar().map_err(|e| Failure::Local(e.message))?;
        match readmex::request(method, path, body, &jar) {
            Ok(answer) => {
                if !answer.set_cookies.is_empty() {
                    let mut next = jar.clone();
                    let mut changed = false;
                    for cookie in &answer.set_cookies {
                        changed |= next.set(cookie);
                    }
                    // Only a session refreshed; signed out, nothing new is kept.
                    if changed && !jar.is_empty() {
                        self.keep(next).map_err(|e| Failure::Local(e.message))?;
                    }
                }
                Ok(answer.json)
            }
            Err(Failure::SignedOut) if !jar.is_empty() => {
                self.forget().map_err(|e| Failure::Local(e.message))?;
                Err(Failure::SignedOut)
            }
            Err(failure) => Err(failure),
        }
    }

    fn jar(&self) -> Result<Jar, PluginError> {
        let mut slot = self.jar.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(jar) = slot.as_ref() {
            return Ok(jar.clone());
        }
        let saved: SecretValue = self.host()?.call_as(method::SECRETS_GET, StorageKey { key: SESSION_KEY.into() })?;
        let jar = Jar::parse(saved.value.as_deref().unwrap_or_default());
        *slot = Some(jar.clone());
        Ok(jar)
    }

    fn keep(&self, jar: Jar) -> Result<(), PluginError> {
        let params = SecretSetParams { key: SESSION_KEY.into(), value: jar.header() };
        self.host()?.call_as::<Value>(method::SECRETS_SET, params)?;
        *self.jar.lock().unwrap_or_else(|p| p.into_inner()) = Some(jar);
        Ok(())
    }

    fn forget(&self) -> Result<(), PluginError> {
        self.host()?.call_as::<Value>(method::SECRETS_DELETE, StorageKey { key: SESSION_KEY.into() })?;
        *self.jar.lock().unwrap_or_else(|p| p.into_inner()) = Some(Jar::default());
        Ok(())
    }
}

/// A community's name on ReadmeX: lowercase letters, digits, `_` and `-`.
fn valid_slug(slug: &str) -> bool {
    (2..=40).contains(&slug.len())
        && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// ReadmeX's ids, which go into paths: checked to be just that.
fn uuid(text: &str) -> Result<String, PluginError> {
    let ok = text.len() == 36
        && text
            .char_indices()
            .all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
    ok.then(|| text.to_ascii_lowercase()).ok_or_else(|| invalid(format!("{text:?} is not an id")))
}

/// A page of messages, for the window: the messages as ReadmeX gives them, whether there are more, where the next
/// look for new ones starts (`cursor`), and whether the user may write here.
fn messages(page: &Value) -> Value {
    let cursor = page.get("syncCursor").or_else(|| page.get("head")).and_then(Value::as_u64);
    json!({
        "messages": page.get("messages").cloned().unwrap_or_else(|| json!([])),
        "hasMore": page.get("hasMore").and_then(Value::as_bool).unwrap_or(false),
        "cursor": cursor,
        "canPost": page.get("canPost").and_then(Value::as_bool).unwrap_or(false),
        "ai": page.get("ai").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// ReadmeX's top stories of the day, each with its page on ReadmeX.
fn headlines(feed: &Value) -> Value {
    let list = feed.get("headlines").and_then(Value::as_array).cloned().unwrap_or_default();
    let items: Vec<Value> = list
        .iter()
        .filter_map(|h| {
            let slug =
                h.get("slug").and_then(Value::as_str).filter(|s| !s.is_empty() && !s.contains(['/', '?', '#']))?;
            Some(json!({
                "id": h.get("id"),
                "title": h.get("title"),
                "source": h.get("source_name"),
                "url": format!("{}/story/{slug}", readmex::ORIGIN),
            }))
        })
        .collect();
    json!({ "headlines": items })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Storage and the credential store, in memory.
    #[derive(Default)]
    struct FakeHost {
        storage: Mutex<HashMap<String, Value>>,
        secrets: Mutex<HashMap<String, String>>,
    }

    impl HostApi for FakeHost {
        fn call(&self, name: &str, params: Value) -> Result<Value, PluginError> {
            let key = params["key"].as_str().unwrap_or_default().to_string();
            Ok(match name {
                method::STORAGE_GET => json!({ "value": self.storage.lock().unwrap().get(&key).cloned() }),
                method::STORAGE_SET => {
                    self.storage.lock().unwrap().insert(key, params["value"].clone());
                    Value::Null
                }
                method::SECRETS_GET => json!({ "value": self.secrets.lock().unwrap().get(&key).cloned() }),
                method::SECRETS_SET => {
                    self.secrets.lock().unwrap().insert(key, params["value"].as_str().unwrap().into());
                    Value::Null
                }
                method::SECRETS_DELETE => {
                    self.secrets.lock().unwrap().remove(&key);
                    Value::Null
                }
                other => return Err(PluginError::new(ErrorCode::UnknownMethod, other)),
            })
        }
    }

    fn plugin() -> Shared {
        let shared = Shared::default();
        let _ = shared.host.set(Arc::new(FakeHost::default()));
        shared
    }

    #[test]
    fn the_community_is_a_setting() {
        let shared = plugin();
        assert_eq!(shared.run("status", &json!({})).unwrap()["community"], "duolo");
        let changed = shared.run("setCommunity", &json!({ "community": " AI_Products " })).unwrap();
        assert_eq!(changed["community"], "ai_products");
        assert!(changed["user"].is_null());
        assert!(shared.run("setCommunity", &json!({ "community": "../x" })).is_err());
        assert_eq!(shared.run("status", &json!({})).unwrap()["community"], "ai_products");
    }

    /// Against readmex.ai as a guest: `cargo test -p duolo-community -- --ignored`.
    #[test]
    #[ignore = "reaches readmex.ai"]
    fn reads_a_community_on_readmex() {
        let shared = plugin();
        shared.run("setCommunity", &json!({ "community": "ai_products" })).unwrap();
        let room = shared.run("room", &json!({})).unwrap();
        assert_eq!(room["community"]["joined"], false);
        let id = room["room"]["id"].as_str().unwrap().to_string();
        let page = shared.run("messages", &json!({ "room": id })).unwrap();
        assert_eq!(page["canPost"], false);
        let cursor = page["cursor"].as_u64().unwrap();
        let newer = shared.run("messages", &json!({ "room": id, "after": cursor })).unwrap();
        assert_eq!(newer["messages"], json!([]));
        let news = shared.run("headlines", &json!({})).unwrap();
        assert!(!news["headlines"].as_array().unwrap().is_empty());
        let send = shared
            .run("send", &json!({ "room": id, "body": "hi", "clientId": "6a2277c9-5d28-46bd-b114-f5c71f0667d8" }));
        assert!(send.is_err(), "a guest can't write");
        shared.run("setCommunity", &json!({ "community": "no_such_community_xyz" })).unwrap();
        let missing = shared.run("room", &json!({})).unwrap_err();
        assert_eq!(missing.message, duolo_core::t("community.error.noCommunity"));
        let wrong = shared.run("signIn", &json!({ "email": "nobody@example.invalid", "password": "not-the-password" }));
        assert_eq!(wrong.unwrap_err().message, duolo_core::t("community.error.wrongPassword"));
    }

    #[test]
    fn names_and_ids_are_checked() {
        assert!(valid_slug("duolo") && valid_slug("ai_products") && valid_slug("open-source"));
        assert!(!valid_slug("a") && !valid_slug("Duolo") && !valid_slug("../x") && !valid_slug("a b"));
        assert_eq!(uuid("6A2277C9-5d28-46bd-b114-f5c71f0667d8").unwrap(), "6a2277c9-5d28-46bd-b114-f5c71f0667d8");
        assert!(uuid("6a2277c9-5d28-46bd-b114-f5c71f0667d").is_err());
        assert!(uuid("6a2277c9/5d28-46bd-b114-f5c71f0667d8").is_err());
        assert!(uuid("").is_err());
    }

    #[test]
    fn pages_and_headlines_keep_what_the_window_uses() {
        let page = json!({ "messages": [{ "id": "a", "seq": 9 }], "hasMore": true, "syncCursor": 9, "head": 9,
            "canPost": false, "ai": true, "aiRequests": [] });
        assert_eq!(
            messages(&page),
            json!({ "messages": [{ "id": "a", "seq": 9 }], "hasMore": true, "cursor": 9, "canPost": false, "ai": true })
        );
        let feed = json!({ "items": [], "headlines": [
            { "id": "1", "slug": "a-story-1", "title": "A", "rank": 1, "source_name": "TechRadar" },
            { "id": "2", "slug": "../bad", "title": "B", "rank": 2, "source_name": null },
        ]});
        assert_eq!(
            headlines(&feed),
            json!({ "headlines": [{ "id": "1", "title": "A", "source": "TechRadar",
                "url": "https://readmex.ai/story/a-story-1" }] })
        );
        assert_eq!(headlines(&json!({})), json!({ "headlines": [] }));
    }
}
