// Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
//! Single-host accounts with individual expiring bearer sessions. Never expose
//! verification codes or report delivery on operations that did not send mail.
use super::{persistence::ApiError, AppState};
use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use candel_auth::{send_mailcow_verification_email, AccountManager, AuthError, PublicUserProfile};
use serde::{Deserialize, Serialize};

fn auth_error(e: AuthError) -> ApiError {
    let code = match &e {
        AuthError::Storage(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                "account storage unavailable; no change acknowledged".into(),
            )
        }
        AuthError::EmailAlreadyExists => StatusCode::CONFLICT,
        AuthError::InvalidCredentials | AuthError::Unauthorized => StatusCode::UNAUTHORIZED,
        AuthError::EmailNotVerified => StatusCode::FORBIDDEN,
        AuthError::TooManyOtpAttempts | AuthError::ResendCooldown => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_REQUEST,
    };
    (code, e.to_string())
}
async fn account_work<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(AccountManager) -> Result<T, AuthError> + Send + 'static,
) -> Result<T, ApiError> {
    let permit = state.auth_slots.clone().try_acquire_owned().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "account service busy; retry shortly".into(),
        )
    })?;
    let accounts = state.accounts.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f(accounts)
    })
    .await
    .map_err(|_| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "account task interrupted".into(),
        )
    })?
    .map_err(auth_error)
}
const COOKIE: &str = "candel_session";
fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    let mut matches = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|v| v.trim().split_once('='))
        .filter(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v);
    let first = matches.next()?;
    if matches.next().is_some() {
        None
    } else {
        Some(first)
    }
}
fn token(headers: &HeaderMap) -> Result<String, ApiError> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, value)| value);
    let raw = if headers.contains_key(header::AUTHORIZATION) {
        bearer
    } else {
        cookie_token(headers)
    };
    raw.filter(|v| !v.is_empty() && v.len() <= 128 && !v.contains(char::is_whitespace))
        .map(str::to_owned)
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "valid session required".to_owned(),
        ))
}
fn wants_cookie(headers: &HeaderMap) -> bool {
    headers.contains_key(header::ORIGIN)
        || headers
            .get("x-candel-session")
            .is_some_and(|v| v == "cookie")
        || cookie_token(headers).is_some()
}
fn cookie_header(headers: &HeaderMap, value: &str, age: u32) -> HeaderValue {
    // Never trust forwarded headers; the only supported deployment is an
    // explicitly same-origin loopback service. Cookies are host-only.
    let secure = headers
        .get(header::ORIGIN)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|o| o.starts_with("https://"));
    let suffix = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/api/v1; Max-Age={age}{suffix}"
    ))
    .expect("generated session cookie contains only ASCII token bytes")
}
fn signed(
    headers: &HeaderMap,
    p: PublicUserProfile,
    token: String,
    message: &'static str,
) -> Response {
    if wants_cookie(headers) {
        let set = cookie_header(headers, &token, 30 * 24 * 60 * 60);
        let mut res = Json(AuthResponse {
            profile: p,
            session_token: None,
            mailcow_sent: false,
            message,
        })
        .into_response();
        res.headers_mut().insert(header::SET_COOKIE, set);
        res
    } else {
        Json(AuthResponse {
            profile: p,
            session_token: Some(token),
            mailcow_sent: false,
            message,
        })
        .into_response()
    }
}
pub(crate) async fn who(
    state: &AppState,
    h: &HeaderMap,
) -> Result<(PublicUserProfile, i64), ApiError> {
    let t = token(h)?;
    account_work(state, move |a| a.session_profile(&t)).await
}
#[derive(Serialize)]
pub(crate) struct AuthResponse {
    profile: PublicUserProfile,
    session_token: Option<String>,
    mailcow_sent: bool,
    message: &'static str,
}
#[derive(Deserialize)]
pub(crate) struct RegisterRequest {
    email: String,
    #[serde(default)]
    display_name: String,
    password: String,
}
#[derive(Deserialize)]
pub(crate) struct VerifyRequest {
    email: String,
    code: String,
}
#[derive(Deserialize)]
pub(crate) struct LoginRequest {
    email: String,
    password: String,
}
#[derive(Deserialize)]
pub(crate) struct ResendRequest {
    email: String,
}
async fn deliver(
    cfg: candel_auth::MailcowConfig,
    p: PublicUserProfile,
    otp: String,
) -> Result<Json<AuthResponse>, ApiError> {
    send_mailcow_verification_email(&cfg, &p.email, &p.display_name, &otp)
        .await
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "verification email was not accepted by the mail server; retry later".to_owned(),
            )
        })?;
    Ok(Json(AuthResponse {
        profile: p,
        session_token: None,
        mailcow_sent: true,
        message: "Mail server accepted the verification email. Check your inbox.",
    }))
}
async fn config(state: &AppState) -> Result<candel_auth::MailcowConfig, ApiError> {
    let cfg = account_work(state, |a| a.try_mailcow_config()).await?;
    if !cfg.is_ready() {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "email verification is not configured; no code was issued".into(),
        ));
    }
    Ok(cfg)
}
pub(crate) async fn register(
    State(state): State<AppState>,
    Json(r): Json<RegisterRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    let cfg = config(&state).await?;
    let (p, otp) = account_work(&state, move |a| {
        a.register_pending(&r.email, &r.display_name, &r.password)
    })
    .await?;
    deliver(cfg, p, otp).await
}
pub(crate) async fn resend(
    State(state): State<AppState>,
    Json(r): Json<ResendRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    let cfg = config(&state).await?;
    let (p, otp) = account_work(&state, move |a| a.regenerate_otp(&r.email)).await?;
    deliver(cfg, p, otp).await
}
pub(crate) async fn verify(
    State(state): State<AppState>,
    h: HeaderMap,
    Json(r): Json<VerifyRequest>,
) -> Result<Response, ApiError> {
    let (p, t) = account_work(&state, move |a| a.verify_email_otp(&r.email, &r.code)).await?;
    Ok(signed(&h, p, t, "Account email verified."))
}
pub(crate) async fn login(
    State(state): State<AppState>,
    h: HeaderMap,
    Json(r): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let (p, t) = account_work(&state, move |a| a.login(&r.email, &r.password)).await?;
    Ok(signed(&h, p, t, "Signed in."))
}
pub(crate) async fn session(
    State(state): State<AppState>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (profile, expires_at_ms) = who(&state, &h).await?;
    Ok(Json(
        serde_json::json!({"profile":profile,"expires_at_ms":expires_at_ms}),
    ))
}
pub(crate) async fn logout(
    State(state): State<AppState>,
    h: HeaderMap,
) -> Result<Response, ApiError> {
    // Expired/already-revoked cookies are idempotently removed. A genuine
    // persistence failure is reported rather than pretending logout succeeded.
    let cookie = wants_cookie(&h);
    match token(&h) {
        Ok(t) => match account_work(&state, move |a| a.revoke_session(&t)).await {
            Err((StatusCode::UNAUTHORIZED, _)) if cookie => {}
            other => other?,
        },
        Err(_) if cookie => {}
        Err(error) => return Err(error),
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    if cookie {
        res.headers_mut()
            .insert(header::SET_COOKIE, cookie_header(&h, "", 0));
    }
    Ok(res)
}
