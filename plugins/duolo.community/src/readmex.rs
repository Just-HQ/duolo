//! ReadmeX's API for its native apps (ReadmeX's `mobile-app/native/shared/api-contract.md`), as Duolo uses it.
//! Signed in, a request carries the session cookie ReadmeX set ([`Jar`]); every write carries ReadmeX's origin,
//! which its same-origin check wants. ReadmeX's errors become the user's: [`Failure`].

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;

pub const ORIGIN: &str = "https://readmex.ai";
/// One request; the host gives a call 30 seconds.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The largest answer read: a page of messages, the home feed with its headlines.
const MAX_JSON: u64 = 8 * 1024 * 1024;
/// The largest image downloaded for a message (ReadmeX's chat files are 10 MiB at most).
pub const MAX_IMAGE: u64 = 10 * 1024 * 1024;

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            // Cookies come from ReadmeX only: a redirect elsewhere is not followed with them.
            .max_redirects(0)
            .build()
            .into()
    })
}

/// The language ReadmeX answers in: it has Chinese and English.
pub fn lang() -> &'static str {
    if duolo_core::i18n::locale().starts_with("zh") {
        "zh"
    } else {
        "en"
    }
}

/// Why a request failed, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// ReadmeX doesn't know who this is (the session ended): sign in again.
    SignedOut,
    /// No community by that name.
    NoCommunity,
    /// ReadmeX's own code (`error.joinTheCommunityToChat`, `INVALID_OTP`) and its sentence, in
    /// [`lang`].
    Refused { status: u16, code: String, text: String },
    /// ReadmeX couldn't be reached.
    Network(String),
    /// ReadmeX answered, but not with what it should (a proxy's page, a change on its side).
    Unexpected,
    /// Duolo couldn't read or keep the session (the credential store), as Duolo told it.
    Local(String),
}

impl Failure {
    /// In the user's language. ReadmeX's codes Duolo knows have its own words; for the others ReadmeX's sentence
    /// (Chinese or English) is shown with them.
    pub fn message(&self) -> String {
        match self {
            Self::SignedOut => duolo_core::t("community.error.signedOut"),
            Self::NoCommunity => duolo_core::t("community.error.noCommunity"),
            Self::Refused { status, code, text } => match (code.as_str(), *status) {
                ("INVALID_OTP", _) => duolo_core::t("community.error.wrongCode"),
                ("OTP_EXPIRED" | "TOO_MANY_ATTEMPTS", _) => duolo_core::t("community.error.codeExpired"),
                ("INVALID_EMAIL", _) => duolo_core::t("community.error.badEmail"),
                ("error.joinTheCommunityToChat", _) => duolo_core::t("community.error.joinFirst"),
                (_, 429) => duolo_core::t("community.error.tooMany"),
                _ if text.is_empty() => duolo_core::tf("community.error.failed", &[("detail", &status)]),
                _ => duolo_core::tf("community.error.failed", &[("detail", text)]),
            },
            Self::Network(detail) => duolo_core::tf("community.error.network", &[("detail", detail)]),
            Self::Unexpected => duolo_core::t("community.error.unexpected"),
            Self::Local(message) => message.clone(),
        }
    }
}

/// The session cookies ReadmeX set, as the `Cookie` header that sends them back (`a=1; b=2`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Jar(Vec<(String, String)>);

impl Jar {
    pub fn parse(header: &str) -> Self {
        let pairs = header.split(';').filter_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (!name.is_empty() && !value.is_empty()).then(|| (name.to_string(), value.to_string()))
        });
        Self(pairs.collect())
    }

    pub fn header(&self) -> String {
        self.0.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes one `Set-Cookie` in: a new value, or gone when it is cleared (empty, or `Max-Age` 0). Returns whether
    /// it changed.
    pub fn set(&mut self, set_cookie: &str) -> bool {
        let mut parts = set_cookie.split(';');
        let Some((name, value)) = parts.next().and_then(|p| p.trim().split_once('=')) else { return false };
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let expired = parts.any(|attr| {
            let attr = attr.trim().to_ascii_lowercase();
            attr.strip_prefix("max-age=").is_some_and(|age| age.trim().parse::<i64>().is_ok_and(|age| age <= 0))
        });
        let value = value.trim().trim_matches('"');
        let at = self.0.iter().position(|(n, _)| n == name);
        match (at, expired || value.is_empty()) {
            (Some(i), true) => {
                self.0.remove(i);
                true
            }
            (None, true) => false,
            (Some(i), false) if self.0[i].1 == value => false,
            (Some(i), false) => {
                self.0[i].1 = value.to_string();
                true
            }
            (None, false) => {
                self.0.push((name.to_string(), value.to_string()));
                true
            }
        }
    }
}

/// What came back: the JSON (`null` for none), and the cookies it set.
#[derive(Debug)]
pub struct Answer {
    pub json: Value,
    pub set_cookies: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// A request to ReadmeX at `path` (with its query; `lang` is added), with the session when there is one.
pub fn request(method: Method, path: &str, body: Option<&Value>, jar: &Jar) -> Result<Answer, Failure> {
    let url = with_lang(&format!("{ORIGIN}{path}"));
    let cookie = jar.header();
    let result = match method {
        Method::Get => {
            let mut req = agent().get(&url).header("accept", "application/json").header("accept-language", lang());
            if !cookie.is_empty() {
                req = req.header("cookie", &cookie);
            }
            req.call()
        }
        Method::Post => {
            let mut req = agent()
                .post(&url)
                .header("accept", "application/json")
                .header("accept-language", lang())
                .header("origin", ORIGIN);
            if !cookie.is_empty() {
                req = req.header("cookie", &cookie);
            }
            match body {
                Some(body) => req.send_json(body),
                None => req.send_empty(),
            }
        }
    };
    let mut res = result.map_err(|e| Failure::Network(e.to_string()))?;
    let status = res.status().as_u16();
    let set_cookies =
        res.headers().get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).map(str::to_string).collect();
    let text =
        res.body_mut().with_config().limit(MAX_JSON).read_to_string().map_err(|e| Failure::Network(e.to_string()))?;
    let json: Value =
        if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) };
    if (200..300).contains(&status) {
        return Ok(Answer { json, set_cookies });
    }
    Err(refusal(status, &json))
}

/// A private image of a message, downloaded with the session: its type and bytes.
pub fn image(path: &str, jar: &Jar) -> Result<(String, Vec<u8>), Failure> {
    let mut req = agent().get(format!("{ORIGIN}{path}")).header("accept", "image/*");
    let cookie = jar.header();
    if !cookie.is_empty() {
        req = req.header("cookie", &cookie);
    }
    let mut res = req.call().map_err(|e| Failure::Network(e.to_string()))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(refusal(status, &Value::Null));
    }
    let mime = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // Only pictures are shown, and never as a page: SVG can carry scripts.
    if !mime.starts_with("image/") || mime.contains("svg") {
        return Err(Failure::Unexpected);
    }
    let bytes =
        res.body_mut().with_config().limit(MAX_IMAGE).read_to_vec().map_err(|e| Failure::Network(e.to_string()))?;
    Ok((mime, bytes))
}

fn with_lang(url: &str) -> String {
    let join = if url.contains('?') { '&' } else { '?' };
    format!("{url}{join}lang={}", lang())
}

/// ReadmeX's errors are `{code, error, params}`; its sign-in's (Better Auth) are `{code, message}`.
pub fn refusal(status: u16, json: &Value) -> Failure {
    let code = json.get("code").and_then(Value::as_str).unwrap_or_default().to_string();
    if code == "error.communityNotFound" {
        return Failure::NoCommunity;
    }
    if status == 401 && !code.starts_with("INVALID_") && code != "EMAIL_NOT_VERIFIED" {
        return Failure::SignedOut;
    }
    let text = ["error", "message"]
        .iter()
        .find_map(|k| json.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect();
    Failure::Refused { status, code, text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_jar_follows_set_cookie() {
        let mut jar = Jar::default();
        assert!(jar.set("__Secure-better-auth.session_token=abc.def; Path=/; HttpOnly; Secure; SameSite=Lax"));
        assert!(jar.set("better-auth.session_data=xyz; Max-Age=300; Path=/"));
        assert_eq!(jar.header(), "__Secure-better-auth.session_token=abc.def; better-auth.session_data=xyz");
        assert!(!jar.set("better-auth.session_data=xyz; Path=/"), "the same value is no change");
        assert!(jar.set("better-auth.session_data=; Max-Age=0; Path=/"));
        assert!(!jar.set("unknown=; Max-Age=0"));
        assert_eq!(Jar::parse(&jar.header()), jar);
        assert!(jar.set("__Secure-better-auth.session_token=new; Max-Age=0"), "Max-Age 0 clears it");
        assert!(jar.is_empty());
        assert!(Jar::parse("").is_empty());
    }

    #[test]
    fn readmex_errors_are_told_apart() {
        assert_eq!(refusal(404, &json!({"code": "error.communityNotFound", "error": "x"})), Failure::NoCommunity);
        assert_eq!(refusal(401, &json!({"code": "error.signIn"})), Failure::SignedOut);
        assert_eq!(refusal(401, &Value::Null), Failure::SignedOut);
        let wrong = refusal(400, &json!({"code": "INVALID_OTP", "message": "Invalid OTP"}));
        assert_eq!(wrong, Failure::Refused { status: 400, code: "INVALID_OTP".into(), text: "Invalid OTP".into() });
        assert_eq!(wrong.message(), duolo_core::t("community.error.wrongCode"));
        let expired = refusal(403, &json!({"code": "TOO_MANY_ATTEMPTS", "message": "Too many attempts"}));
        assert_eq!(expired.message(), duolo_core::t("community.error.codeExpired"));
        let other = refusal(400, &json!({"code": "error.bodyTooLong", "error": "Too long"}));
        assert!(other.message().contains("Too long"));
    }

    #[test]
    fn lang_goes_on_every_request() {
        assert!(with_lang("https://readmex.ai/api/x").contains("/api/x?lang="));
        assert!(with_lang("https://readmex.ai/api/x?after=3").contains("?after=3&lang="));
    }
}
