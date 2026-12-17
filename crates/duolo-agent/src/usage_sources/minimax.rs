//! MiniMax Coding Plan quota via `GET /v1/api/openplatform/coding_plan/remains`.
//! Supports API key (`MINIMAX_API_KEY`) or session cookie (`MINIMAX_COOKIE` containing `_token`),
//! and overseas (`platform.minimax.io`) or CN (`www.minimaxi.com`) endpoints.

use std::time::Duration;

use super::*;

#[derive(Debug)]
pub(crate) struct MiniMax;

const OVERSEAS_URL: &str = "https://platform.minimax.io/v1/api/openplatform/coding_plan/remains";
const CN_URL: &str = "https://www.minimaxi.com/v1/api/openplatform/coding_plan/remains";
const OVERSEAS_REFERER: &str = "https://platform.minimax.io/console/usage";
const CN_REFERER: &str = "https://platform.minimaxi.com/console/usage";
const WEEK_MINUTES: u32 = 7 * 24 * 60;

impl UsageSource for MiniMax {
    fn plan(&self, at: &UsageLocation, now: u64) -> Result<UsagePlan, NoQuery> {
        let cn = at.env_var("MINIMAX_ENDPOINT_MODE").is_some_and(|m| m.eq_ignore_ascii_case("cn"))
            || at.env_var("MINIMAX_BASE_URL").is_some_and(|u| u.contains("minimaxi.com"));
        let url = if cn { CN_URL } else { OVERSEAS_URL }.to_string();
        let headers = if let Some(api_key) = at.env_var("MINIMAX_API_KEY") {
            vec![("Authorization".into(), format!("Bearer {api_key}")), ("Accept".into(), "application/json".into())]
        } else if let Some(cookie) = at.env_var("MINIMAX_COOKIE").filter(|c| c.contains("_token")) {
            let mut h = vec![
                ("Cookie".into(), cookie.clone()),
                ("Accept".into(), "application/json, text/plain, */*".into()),
                ("Referer".into(), if cn { CN_REFERER } else { OVERSEAS_REFERER }.into()),
            ];
            if let Some(group_id) =
                at.env_var("MINIMAX_GROUP_ID").or_else(|| extract_cookie(&cookie, "minimax_group_id_v2"))
            {
                h.push(("X-Group-Id".into(), group_id));
            }
            h
        } else {
            return Err(NoQuery::SignedOut);
        };
        let stepper = MiniMaxStepper { url, headers, now };
        Ok(UsagePlan::Steps { email: None, plan: None, renews_at: None, stepper: Box::new(stepper) })
    }
}

struct MiniMaxStepper {
    url: String,
    headers: Vec<(String, String)>,
    now: u64,
}

impl std::fmt::Debug for MiniMaxStepper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MiniMaxStepper").field("url", &self.url).finish_non_exhaustive()
    }
}

impl UsageStepper for MiniMaxStepper {
    fn start(&mut self) -> StepAction {
        StepAction::Http(UsageHttpRequest {
            method: HttpMethod::Get,
            url: self.url.clone(),
            headers: self.headers.clone(),
            body: None,
            content_type: None,
            timeout: Duration::from_secs(12),
        })
    }

    fn step(&mut self, input: StepInput) -> StepAction {
        match input {
            StepInput::Http { status: 401 | 403, .. } => StepAction::SignedOut("token refused"),
            StepInput::Http { status: 429, retry_after, .. } => {
                StepAction::RateLimited { retry_after, why: "too many requests".into() }
            }
            StepInput::Http { status, body, .. } if (200..=299).contains(&status) => {
                let Ok(value) = serde_json::from_str::<Value>(&body) else {
                    return StepAction::Failed("unreadable MiniMax usage answer".into());
                };
                parse_minimax(&value, self.now)
            }
            StepInput::Http { status, .. } => StepAction::Failed(format!("answered {status}")),
            StepInput::HttpError(err) => StepAction::Failed(err),
            _ => StepAction::Failed("unexpected step input".into()),
        }
    }
}

fn parse_minimax(body: &Value, now: u64) -> StepAction {
    if let Some(code) = body.pointer("/base_resp/status_code").and_then(Value::as_i64) {
        if code == 1004 {
            return StepAction::SignedOut("MiniMax credentials expired");
        }
        if code != 0 {
            let msg = body.pointer("/base_resp/status_msg").and_then(Value::as_str).unwrap_or("MiniMax API error");
            return StepAction::Failed(format!("MiniMax error {code}: {msg}"));
        }
    }
    let Some(items) = body.get("model_remains").and_then(Value::as_array) else {
        return StepAction::Failed("no model_remains in answer".into());
    };
    let chosen = items
        .iter()
        .find(|item| item.get("model_name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case("general")))
        .or_else(|| (items.len() == 1).then_some(&items[0]))
        .or_else(|| items.first());
    let Some(item) = chosen else {
        return StepAction::Failed("empty model_remains".into());
    };

    let mut windows = Vec::new();
    if let Some(rem) = item.get("current_interval_remaining_percent").and_then(Value::as_f64) {
        let resets_at =
            item.get("end_time").and_then(Value::as_u64).map(|t| if t > 100_000_000_000 { t / 1000 } else { t });
        windows.push(UsageWindow { minutes: 300, percent: (100.0 - rem).clamp(0.0, 100.0), resets_at, model: None });
    }
    if let Some(rem) = item.get("current_weekly_remaining_percent").and_then(Value::as_f64) {
        let resets_at = item.get("weekly_remains_time").and_then(Value::as_u64).map(|ms| now + ms / 1000);
        windows.push(UsageWindow {
            minutes: WEEK_MINUTES,
            percent: (100.0 - rem).clamp(0.0, 100.0),
            resets_at,
            model: None,
        });
    }
    if windows.is_empty() {
        return StepAction::Failed("no usage windows in MiniMax answer".into());
    }
    StepAction::Done(UsageReport { windows, ..UsageReport::default() })
}

fn extract_cookie(header: &str, name: &str) -> Option<String> {
    header.split(';').find_map(|part| {
        let (k, v) = part.trim().split_once('=')?;
        (k.trim() == name).then(|| v.trim().to_string()).filter(|v| !v.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_minimax_coding_plan_remains() {
        let body = json!({
            "base_resp": {"status_code": 0, "status_msg": ""},
            "model_remains": [{
                "model_name": "general",
                "current_interval_remaining_percent": 62.0,
                "end_time": 1_795_010_000_000u64,
                "current_weekly_remaining_percent": 80.0,
                "weekly_remains_time": 3_600_000u64
            }]
        });
        let StepAction::Done(report) = parse_minimax(&body, 1_795_000_000) else { panic!("expected Done") };
        assert_eq!(report.windows.len(), 2);
        assert_eq!(report.windows[0].minutes, 300);
        assert_eq!(report.windows[0].percent, 38.0);
        assert_eq!(report.windows[0].resets_at, Some(1_795_010_000));
        assert_eq!(report.windows[1].minutes, 10080);
        assert_eq!(report.windows[1].percent, 20.0);
        assert_eq!(report.windows[1].resets_at, Some(1_795_003_600));
    }

    #[test]
    fn treats_status_code_1004_as_signed_out() {
        let body = json!({"base_resp": {"status_code": 1004, "status_msg": "cookie expired"}});
        assert!(matches!(parse_minimax(&body, 0), StepAction::SignedOut(_)));
    }
}
