//! Signing in in the browser, with GitHub or Google (ReadmeX's `mobile-app/native/shared/api-contract.md`, "Duolo
//! desktop"). ReadmeX's page signs the user in (at once when the browser already is), asks them to continue in
//! Duolo, and sends a one-time code to a port on this computer that Duolo listens on for this one sign-in
//! (RFC 8252). Only the Duolo that made the PKCE verifier can turn that code into a session.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use duolo_plugin_api::PluginError;
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::readmex::{self, Failure, Jar, Method};
use crate::{failed, invalid, Shared};

const PROVIDERS: &[&str] = &["github", "google"];
/// How long the browser has to come back.
const WAIT: Duration = Duration::from_secs(10 * 60);
/// How often the port is looked at while waiting: the wait ends this soon after it is cancelled.
const LOOK: Duration = Duration::from_millis(250);
/// The browser's request is a line and a few headers.
const MAX_REQUEST: usize = 16 * 1024;

/// The sign-in in the browser, if one was started. `id` changes when one starts or is cancelled: the wait for an
/// older one ends.
#[derive(Debug, Default)]
pub struct Flow {
    id: u64,
    state: State,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Waiting,
    Done,
    Failed(String),
}

impl Flow {
    /// `{ state: "idle" | "waiting" | "done" | "failed", error }`, for the window.
    pub fn state(&self) -> Value {
        match &self.state {
            State::Idle => json!({ "state": "idle" }),
            State::Waiting => json!({ "state": "waiting" }),
            State::Done => json!({ "state": "done" }),
            State::Failed(error) => json!({ "state": "failed", "error": error }),
        }
    }

    /// Ends the sign-in and returns what its state was: `done` means it had signed in (the session is kept).
    pub fn cancel(&mut self) -> Value {
        let was = self.state();
        self.id += 1;
        self.state = State::Idle;
        was
    }

    /// Cancels sign-in `id` only, when given and it isn't the current one.
    pub fn cancel_only(&mut self, id: Option<u64>) -> Value {
        match id {
            Some(id) if id != self.id => json!({ "state": "idle" }),
            _ => self.cancel(),
        }
    }
}

/// `{ providers: [...] }`: those of [`PROVIDERS`] that ReadmeX's native config (`providers.<name>: true`) offers.
pub fn providers(config: &Value) -> Value {
    let on = |name: &&&str| config.get("providers").and_then(|p| p.get(**name)).and_then(Value::as_bool) == Some(true);
    json!({ "providers": PROVIDERS.iter().filter(on).collect::<Vec<_>>() })
}

/// Starts a sign-in with `provider` in place of any other, and returns `{ url, flow }`: ReadmeX's page for the
/// window to open in the browser, and the sign-in's id (`cancelSignIn` takes it). The session is kept when the
/// browser comes back; the window asks `browserState` meanwhile.
pub fn start(shared: &Arc<Shared>, provider: &str) -> Result<Value, PluginError> {
    if !PROVIDERS.contains(&provider) {
        return Err(invalid(format!("no sign-in with {provider:?}")));
    }
    // Registered before anything slow: a cancel from now on ends it.
    let id = {
        let mut flow = shared.browser.lock().unwrap_or_else(|p| p.into_inner());
        flow.cancel();
        flow.state = State::Waiting;
        flow.id
    };
    prepare(shared, provider, id).inspect_err(|_| {
        let mut flow = shared.browser.lock().unwrap_or_else(|p| p.into_inner());
        if flow.id == id {
            flow.state = State::Idle;
        }
    })
}

fn prepare(shared: &Arc<Shared>, provider: &str, id: u64) -> Result<Value, PluginError> {
    let local = |e: std::io::Error| failed(Failure::Local(e.to_string()));
    // This computer only; a port the system picks (above 1024, which ReadmeX requires).
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(local)?;
    listener.set_nonblocking(true).map_err(local)?;
    let port = listener.local_addr().map_err(local)?.port();
    let verifier = token();
    let state = token();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = format!(
        "{}/native-auth?challenge={challenge}&state={state}&platform=duolo&port={port}&provider={provider}&lang={}",
        readmex::ORIGIN,
        readmex::lang()
    );
    // A sign-in of its own: one begun before it that answers later doesn't replace it. (The credential store may
    // take a while: it asks the user.)
    let generation = shared.store(None, Jar::default())?;
    // Cancelled meanwhile: nothing waits on the port, and there is nothing to open.
    if !shared.is_flow(id) {
        return Err(PluginError::new(
            duolo_plugin_api::protocol::ErrorCode::CommandFailed,
            duolo_core::t("community.error.browserExpired"),
        ));
    }
    let sign_in = SignIn { id, generation, state, verifier };
    let waiting = shared.clone();
    std::thread::Builder::new()
        .name("community-sign-in".into())
        .spawn(move || waiting.wait_for_browser(listener, &sign_in))
        .map_err(local)?;
    Ok(json!({ "url": url, "flow": id }))
}

/// One sign-in in the browser: its [`Flow`] id, the session generation it began ([`Shared::store`]), and its
/// PKCE state and verifier.
struct SignIn {
    id: u64,
    generation: u64,
    state: String,
    verifier: String,
}

/// 32 random bytes, as ReadmeX wants a PKCE verifier and a state.
fn token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

impl Shared {
    fn is_flow(&self, id: u64) -> bool {
        self.browser.lock().unwrap_or_else(|p| p.into_inner()).id == id
    }

    /// Marks sign-in `id` done, if it is still the one wanted.
    fn done(&self, id: u64) -> bool {
        let mut flow = self.browser.lock().unwrap_or_else(|p| p.into_inner());
        let current = flow.id == id;
        if current {
            flow.state = State::Done;
        }
        current
    }

    /// Waits for the browser to come back with the code, until the sign-in is cancelled or replaced, or [`WAIT`]
    /// passes.
    fn wait_for_browser(&self, listener: TcpListener, sign_in: &SignIn) {
        let id = sign_in.id;
        let deadline = Instant::now() + WAIT;
        let outcome = loop {
            if !self.is_flow(id) {
                return;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Some(outcome) = self.answer(stream, sign_in) {
                        break outcome;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        break Err(duolo_core::t("community.error.browserExpired"));
                    }
                    std::thread::sleep(LOOK);
                }
                Err(e) => break Err(Failure::Local(e.to_string()).message()),
            }
        };
        // Done is set as the session is kept ([`Shared::finish`]).
        let mut flow = self.browser.lock().unwrap_or_else(|p| p.into_inner());
        if let (true, Err(error)) = (flow.id == id, outcome) {
            flow.state = State::Failed(error);
        }
    }

    /// One request to the port. The browser back with the code: `Some`, with how signing in went, which the
    /// browser is shown too. Anything else (its icon, a wrong state): `None`, still waiting.
    fn answer(&self, mut stream: TcpStream, sign_in: &SignIn) -> Option<Result<(), String>> {
        // An accepted connection may inherit the listener's non-blocking mode.
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
        let target = read_target(&mut stream)?;
        let Some(query) = target.strip_prefix("/callback?") else {
            respond(&mut stream, "404 Not Found", "");
            return None;
        };
        let param = |name: &str| {
            query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')).unwrap_or_default()
        };
        let code = param("code");
        let valid = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if param("state") != sign_in.state || !valid(code) {
            respond(&mut stream, "400 Bad Request", "");
            return None;
        }
        let outcome = self.finish(code, sign_in).map_err(|e| e.message);
        let text = match &outcome {
            Ok(()) => duolo_core::t("community.browserDone"),
            Err(error) => error.clone(),
        };
        respond(&mut stream, "200 OK", &page(&text));
        Some(outcome)
    }
}

impl Shared {
    /// Turns the browser's code into the session, kept only while this sign-in is still the one wanted: cancelled
    /// or replaced before that, it isn't, and after, the cancel finds it done.
    fn finish(&self, code: &str, sign_in: &SignIn) -> Result<(), PluginError> {
        let body = json!({ "code": code, "verifier": sign_in.verifier });
        let answer = readmex::request(Method::Post, "/api/auth/native/exchange", Some(&body), &Jar::default())
            .map_err(failed)?;
        match self.begin(sign_in.generation, &answer.set_cookies, || self.done(sign_in.id))? {
            Some(_) => Ok(()),
            None => Err(PluginError::new(
                duolo_plugin_api::protocol::ErrorCode::CommandFailed,
                duolo_core::t("community.error.browserExpired"),
            )),
        }
    }
}

/// The path and query of a `GET`; `None` for anything else, or nothing readable.
fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 || head.len() + n > MAX_REQUEST {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let line = std::str::from_utf8(&head).ok()?.lines().next()?;
    let mut parts = line.split(' ');
    (parts.next()? == "GET").then_some(())?;
    parts.next().map(str::to_string)
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body.as_bytes()));
}

/// What the browser shows once it is back: one sentence, in the system's colors.
fn page(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"light dark\">\
         <title>Duolo</title></head><body style=\"font: 15px/1.6 system-ui, sans-serif; max-width: 28em; \
         margin: 20vh auto; padding: 0 16px; text-align: center\"><p>{text}</p></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{plugin, plugin_with, FakeHost};

    fn get(port: u16, target: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn the_browser_comes_back_only_with_the_right_state() {
        let shared = plugin();
        assert!(shared.run("browserSignIn", &json!({ "provider": "twitter" })).is_err());
        let url =
            shared.run("browserSignIn", &json!({ "provider": "github" })).unwrap()["url"].as_str().unwrap().to_string();
        let param = |name: &str| {
            let query = url.split_once('?').unwrap().1;
            query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).unwrap().to_string()
        };
        assert!(url.starts_with("https://readmex.ai/native-auth?"));
        assert_eq!((param("platform"), param("provider")), ("duolo".into(), "github".into()));
        assert_eq!((param("challenge").len(), param("state").len()), (43, 43));
        let port: u16 = param("port").parse().unwrap();
        assert!(port >= 1024);
        assert_eq!(shared.run("browserState", &json!({})).unwrap(), json!({ "state": "waiting" }));
        // The browser's icon, a forged state, a code that couldn't be ReadmeX's: still waiting.
        assert!(get(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get(port, "/callback?code=abc&state=wrong").starts_with("HTTP/1.1 400"));
        let state = param("state");
        assert!(get(port, &format!("/callback?code=a%2Fb&state={state}")).starts_with("HTTP/1.1 400"));
        assert_eq!(shared.run("browserState", &json!({})).unwrap()["state"], "waiting");
        // A second sign-in replaces it, and cancelling ends the wait: the port closes.
        let second = shared.run("browserSignIn", &json!({ "provider": "google" })).unwrap();
        assert!(second["url"].as_str().unwrap().contains("provider=google"));
        shared.run("cancelSignIn", &json!({})).unwrap();
        assert_eq!(shared.run("browserState", &json!({})).unwrap(), json!({ "state": "idle" }));
        let closed = Instant::now() + Duration::from_secs(5);
        while TcpStream::connect(("127.0.0.1", port)).is_ok() {
            assert!(Instant::now() < closed, "still listening");
            std::thread::sleep(LOOK);
        }
    }

    #[test]
    fn only_the_providers_readmex_offers() {
        let config = json!({ "providers": { "google": true, "github": false, "watcha": true } });
        assert_eq!(providers(&config), json!({ "providers": ["google"] }));
        assert_eq!(providers(&json!({})), json!({ "providers": [] }));
    }

    #[test]
    fn a_sign_in_cancelled_while_its_account_is_read_is_not_kept() {
        let shared = plugin();
        shared.run("browserSignIn", &json!({ "provider": "github" })).unwrap();
        let id = shared.browser.lock().unwrap().id;
        let generation = shared.jar().unwrap().0;
        // ReadmeX gave the session and its account is being read when the user cancels.
        shared.run("cancelSignIn", &json!({})).unwrap();
        assert!(!shared.commit(generation, Jar::parse("account=browser"), || shared.done(id)).unwrap());
        assert!(shared.jar().unwrap().1.is_empty());
        assert_eq!(shared.run("browserState", &json!({})).unwrap(), json!({ "state": "idle" }));
        // Not cancelled: kept and done together.
        shared.run("browserSignIn", &json!({ "provider": "github" })).unwrap();
        let id = shared.browser.lock().unwrap().id;
        let generation = shared.jar().unwrap().0;
        assert!(shared.commit(generation, Jar::parse("account=browser"), || shared.done(id)).unwrap());
        assert_eq!(shared.jar().unwrap().1.header(), "account=browser");
        assert_eq!(shared.run("browserState", &json!({})).unwrap(), json!({ "state": "done" }));
        shared.run("cancelSignIn", &json!({})).unwrap();
    }

    #[test]
    fn cancelling_a_sign_in_that_finished_says_so() {
        let shared = plugin();
        let started = shared.run("browserSignIn", &json!({ "provider": "github" })).unwrap();
        let id = started["flow"].as_u64().unwrap();
        let generation = shared.jar().unwrap().0;
        // The browser came back and the session is kept; the window hasn't asked yet when the user cancels.
        assert!(shared.commit(generation, Jar::parse("account=browser"), || shared.done(id)).unwrap());
        assert_eq!(shared.run("cancelSignIn", &json!({})).unwrap(), json!({ "state": "done" }));
        assert_eq!(shared.jar().unwrap().1.header(), "account=browser");
    }

    #[test]
    fn a_sign_in_cancelled_while_it_starts_never_waits() {
        let host = Arc::new(FakeHost::default());
        let shared = plugin_with(host.clone());
        // The user cancels while the credential store answers.
        let weak = Arc::downgrade(&shared);
        *host.on_secret.lock().unwrap() = Some(Box::new(move || {
            if let Some(shared) = weak.upgrade() {
                shared.browser.lock().unwrap().cancel();
            }
        }));
        assert!(shared.run("browserSignIn", &json!({ "provider": "github" })).is_err());
        assert_eq!(shared.run("browserState", &json!({})).unwrap(), json!({ "state": "idle" }));
        *host.on_secret.lock().unwrap() = None;
        // Cancelling an older sign-in by its id leaves the current one alone.
        let first = shared.run("browserSignIn", &json!({ "provider": "github" })).unwrap()["flow"].as_u64().unwrap();
        let second = shared.run("browserSignIn", &json!({ "provider": "google" })).unwrap()["flow"].as_u64().unwrap();
        assert_ne!(first, second);
        shared.run("cancelSignIn", &json!({ "flow": first })).unwrap();
        assert_eq!(shared.run("browserState", &json!({})).unwrap()["state"], "waiting");
        shared.run("cancelSignIn", &json!({ "flow": second })).unwrap();
        assert_eq!(shared.run("browserState", &json!({})).unwrap()["state"], "idle");
    }

    #[test]
    fn the_page_shows_text_only() {
        assert!(page("<script>x</script> & more").contains("&lt;script&gt;x&lt;/script&gt; &amp; more"));
    }
}
