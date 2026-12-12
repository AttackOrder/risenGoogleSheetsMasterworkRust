//! HTTP routes.
//!
//! - `GET  /health`        → `ok`
//! - `POST /vet`           → run the autovetter (needs `Authorization: Bearer <VET_API_KEY>`)
//! - `POST /riot/callback` → placeholder for Riot tournament game results (not implemented yet)

use crate::autovetter::Autovetter;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use risen_shared::{
    opgg,
    vetting::{VetRequest, VetRules},
};
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub vetter: Arc<dyn Autovetter>,
    /// Shared secret callers must send. `None` disables the check (local testing only).
    pub api_key: Option<String>,
    /// op.gg region accepted in raw `input`, e.g. `na`.
    pub region: String,
    /// Rules used when a request doesn't send its own.
    pub default_rules: VetRules,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/vet", post(vet))
        .route("/riot/callback", post(riot_callback))
        .with_state(state)
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn authorized(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(expected) = &state.api_key else { return true };
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|got| got == expected)
}

async fn vet(State(state): State<AppState>, headers: HeaderMap, Json(mut req): Json<VetRequest>) -> Response {
    if !authorized(&state, &headers) {
        return error(StatusCode::UNAUTHORIZED, "missing or wrong API key");
    }
    if req.players.is_empty() {
        return error(StatusCode::BAD_REQUEST, "no players to vet");
    }
    for (i, player) in req.players.iter_mut().enumerate() {
        if player.slot.is_empty() {
            player.slot = format!("Player {}", i + 1);
        }
        if player.accounts.is_empty() {
            let Some(input) = player.input.as_deref() else {
                return error(StatusCode::BAD_REQUEST, format!("{}: send `accounts` or `input`", player.slot));
            };
            match opgg::parse_player_input(input, &state.region) {
                Ok(accounts) => player.accounts = accounts,
                Err(e) => return error(StatusCode::BAD_REQUEST, format!("{}: {e}", player.slot)),
            }
        }
    }
    let rules = req.rules.clone().unwrap_or_else(|| state.default_rules.clone());
    if rules.game_windows.is_empty() {
        return error(StatusCode::BAD_REQUEST, "rules.game_windows is empty");
    }
    match state.vetter.vet_roster(&req.players, &rules).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => {
            tracing::error!("autovetter failed: {e:#}");
            error(StatusCode::BAD_GATEWAY, format!("autovetter failed: {e}"))
        }
    }
}

/// Riot's tournament API posts each finished game here. Reporting results from it is
/// planned for later; for now the body is only logged.
async fn riot_callback(body: String) -> StatusCode {
    tracing::info!("Riot tournament callback received (not processed yet): {body}");
    StatusCode::OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autovetter::StubAutovetter;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use tower::ServiceExt;

    fn app() -> Router {
        router(AppState {
            vetter: Arc::new(StubAutovetter),
            api_key: Some("secret".into()),
            region: "na".into(),
            default_rules: VetRules::for_split(2027),
        })
    }

    fn vet_request(auth: Option<&str>, body: serde_json::Value) -> Request<Body> {
        let mut req = Request::post("/vet").header("content-type", "application/json");
        if let Some(a) = auth {
            req = req.header("authorization", format!("Bearer {a}"));
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    #[tokio::test]
    async fn rejects_without_key() {
        let resp = app()
            .oneshot(vet_request(None, json!({"players":[{"input":"A#NA1"}]})))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn vets_raw_input() {
        let body = json!({"players":[
            {"slot":"Top","input":"https://op.gg/fr/lol/summoners/na/Chosen-SKT"},
            {"input":"SCK#goat, guo#1303"}
        ]});
        let resp = app().oneshot(vet_request(Some("secret"), body)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["status"], "approved");
        assert_eq!(v["players"][0]["accounts"][0]["game_name"], "Chosen");
        assert_eq!(v["players"][1]["slot"], "Player 2");
        assert_eq!(v["players"][1]["accounts"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn bad_input_is_400() {
        let body = json!({"players":[{"slot":"Mid","input":"https://op.gg/lol/summoners/euw/Caps-EUW"}]});
        let resp = app().oneshot(vet_request(Some("secret"), body)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }
}
