// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Pure-Rust Mailcow SMTP (`SMTPS :465` implicit TLS + `STARTTLS :587` + plain local test)
//! and Mailcow REST API (`X-API-Key`) integration for account verification OTP emails.

use base64::Engine as _;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, sync::Arc};
use thiserror::Error;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{timeout, Duration},
};
use tokio_rustls::TlsConnector;

#[derive(Debug, Error)]
pub enum MailcowError {
    #[error("Mailcow SMTP is not configured yet (open Settings -> Mailcow & SMTP to set your Mailcow host & mailbox)")]
    NotConfigured,
    #[error("Mailcow connection error: {0}")]
    Connection(String),
    #[error("Mailcow TLS handshake failed: {0}")]
    Tls(String),
    #[error("Mailcow SMTP rejected command ({code}): {message}")]
    SmtpRejected { code: u16, message: String },
    #[error("Mailcow API error: {0}")]
    Api(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SmtpTlsMode {
    /// Port 465 implicit TLS (Mailcow Postfix `smtps` standard)
    #[default]
    ImplicitTls,
    /// Port 587 `STARTTLS` submission (Mailcow Postfix `submission` standard)
    StartTls,
    /// Unencrypted SMTP, accepted only for an explicitly local loopback peer.
    Plain,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailcowConfig {
    pub enabled: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub tls_mode: SmtpTlsMode,
    pub smtp_username: String,
    #[serde(default)]
    pub smtp_password: String,
    pub from_name: String,
    pub from_email: String,
    /// Optional Mailcow web/API base URL (e.g. `https://mail.candel.app`) for `X-API-Key` health checks
    #[serde(default)]
    pub api_base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

impl std::fmt::Debug for MailcowConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailcowConfig")
            .field("enabled", &self.enabled)
            .field("tls_mode", &self.tls_mode)
            .finish_non_exhaustive()
    }
}
impl Default for MailcowConfig {
    fn default() -> Self {
        let env_host = std::env::var("CANDEL_MAILCOW_HOST")
            .or_else(|_| std::env::var("MAILCOW_SMTP_HOST"))
            .unwrap_or_default();
        let env_port = std::env::var("CANDEL_MAILCOW_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(465);
        let env_user = std::env::var("CANDEL_MAILCOW_USER")
            .or_else(|_| std::env::var("MAILCOW_SMTP_USER"))
            .unwrap_or_default();
        let env_pass = std::env::var("CANDEL_MAILCOW_PASS")
            .or_else(|_| std::env::var("MAILCOW_SMTP_PASS"))
            .unwrap_or_default();
        let env_from = std::env::var("CANDEL_MAILCOW_FROM").unwrap_or_else(|_| {
            if env_user.contains('@') {
                env_user.clone()
            } else {
                String::new()
            }
        });
        let default_mode = match env_port {
            587 => SmtpTlsMode::StartTls,
            25 | 2525 => SmtpTlsMode::Plain,
            _ => SmtpTlsMode::ImplicitTls,
        };
        let explicit = std::env::var("CANDEL_MAILCOW_TLS_MODE").ok();
        let tls_mode = match explicit.as_deref() {
            None | Some("") => Some(default_mode),
            Some("implicit_tls") => Some(SmtpTlsMode::ImplicitTls),
            Some("start_tls") => Some(SmtpTlsMode::StartTls),
            Some("plain") => Some(SmtpTlsMode::Plain),
            _ => None,
        };
        Self {
            enabled: !env_host.trim().is_empty() && tls_mode.is_some(),
            smtp_host: env_host,
            smtp_port: env_port,
            tls_mode: tls_mode.unwrap_or(SmtpTlsMode::ImplicitTls),
            smtp_username: env_user,
            smtp_password: env_pass,
            from_name: "Candel Security".to_string(),
            from_email: env_from,
            api_base_url: std::env::var("CANDEL_MAILCOW_API_URL").ok(),
            api_key: std::env::var("CANDEL_MAILCOW_API_KEY").ok(),
        }
    }
}

impl MailcowConfig {
    pub fn is_ready(&self) -> bool {
        let host = self.smtp_host.trim();
        self.enabled
            && !host.is_empty()
            && host.len() <= 253
            && (host.parse::<IpAddr>().is_ok()
                || host.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
            && self.smtp_port > 0
            && crate::accounts::normalize_email(&self.from_email).is_ok()
            && self.from_name.len() <= 160
            && !self.from_name.chars().any(char::is_control)
            && self.smtp_username.len() <= 254
            && !self.smtp_username.chars().any(char::is_control)
            && self.smtp_password.len() <= 2048
            && !self.smtp_password.chars().any(char::is_control)
            && (self.smtp_username.trim().is_empty() == self.smtp_password.is_empty())
            && (self.tls_mode != SmtpTlsMode::Plain
                || host.eq_ignore_ascii_case("localhost")
                || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()))
            && self
                .api_base_url
                .as_deref()
                .is_none_or(|v| v.is_empty() || admin_url(v).is_some())
            && self
                .api_key
                .as_deref()
                .is_none_or(|v| v.len() <= 2048 && !v.chars().any(char::is_control))
    }

    pub fn masked_for_ui(&self) -> MailcowConfigUiDto {
        MailcowConfigUiDto {
            enabled: self.enabled,
            smtp_host: self.smtp_host.clone(),
            smtp_port: self.smtp_port,
            tls_mode: self.tls_mode,
            smtp_username: self.smtp_username.clone(),
            has_smtp_password: !self.smtp_password.is_empty(),
            masked_smtp_password: mask_token(&self.smtp_password),
            from_name: self.from_name.clone(),
            from_email: self.from_email.clone(),
            api_base_url: self.api_base_url.clone().unwrap_or_default(),
            has_api_key: self
                .api_key
                .as_ref()
                .map(|s| !s.is_empty())
                .unwrap_or(false),
            masked_api_key: self.api_key.as_deref().map(mask_token).unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailcowConfigUiDto {
    pub enabled: bool,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub tls_mode: SmtpTlsMode,
    pub smtp_username: String,
    pub has_smtp_password: bool,
    pub masked_smtp_password: String,
    pub from_name: String,
    pub from_email: String,
    pub api_base_url: String,
    pub has_api_key: bool,
    pub masked_api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailcowHealthReport {
    pub smtp_reachable: bool,
    pub smtp_authenticated: bool,
    pub api_checked: bool,
    pub api_healthy: bool,
    pub server_banner: String,
    pub message: String,
}

pub fn mask_token(raw: &str) -> String {
    if raw.trim().is_empty() {
        String::new()
    } else {
        "********".to_owned()
    }
}

#[allow(deprecated)]
fn build_tls_connector() -> TlsConnector {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("rustls protocol versions")
        .with_root_certificates(root_store)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(cfg))
}

async fn read_smtp_response<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<(u16, String), MailcowError> {
    let malformed =
        || MailcowError::Connection("mail server returned an invalid SMTP response".into());
    timeout(Duration::from_secs(10), async {
        let mut full = String::new();
        let mut first = None;
        // Bound each line, total bytes, reply lines and the deadline for the
        // entire response rather than extending it for each line.
        for _ in 0..50 {
            let mut line = Vec::new();
            (&mut *reader)
                .take(1025)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|e| MailcowError::Connection(e.to_string()))?;
            if line.len() > 1024
                || line.last() != Some(&b'\n')
                || full.len() + line.len() > 16 * 1024
            {
                return Err(malformed());
            }
            let text = std::str::from_utf8(&line)
                .map_err(|_| malformed())?
                .trim_end_matches(['\r', '\n']);
            let bytes = text.as_bytes();
            if bytes.len() < 3
                || !bytes[..3].iter().all(u8::is_ascii_digit)
                || !matches!(bytes.get(3), None | Some(b' ') | Some(b'-'))
            {
                return Err(malformed());
            }
            let code = u16::from(bytes[0] - b'0') * 100
                + u16::from(bytes[1] - b'0') * 10
                + u16::from(bytes[2] - b'0');
            if !(200..=599).contains(&code) || first.is_some_and(|c| c != code) {
                return Err(malformed());
            }
            first = Some(code);
            if !full.is_empty() {
                full.push('\n');
            }
            full.push_str(text);
            if bytes.get(3) != Some(&b'-') {
                return Ok((code, full));
            }
        }
        Err(malformed())
    })
    .await
    .map_err(|_| MailcowError::Connection("SMTP read timed out".into()))?
}

async fn send_cmd_expect<S: AsyncRead + AsyncWrite + Unpin>(
    reader: &mut BufReader<S>,
    cmd: &str,
    expected_codes: &[u16],
) -> Result<(u16, String), MailcowError> {
    reader
        .get_mut()
        .write_all(cmd.as_bytes())
        .await
        .map_err(|e| MailcowError::Connection(e.to_string()))?;
    reader
        .get_mut()
        .flush()
        .await
        .map_err(|e| MailcowError::Connection(e.to_string()))?;
    let (code, msg) = read_smtp_response(reader).await?;
    if !expected_codes.contains(&code) {
        return Err(MailcowError::SmtpRejected {
            code,
            message: "requested SMTP step was not accepted".into(),
        });
    }
    Ok((code, msg))
}

async fn run_smtp_session<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    cfg: &MailcowConfig,
    recipient_and_payload: Option<(&str, &str)>,
    read_initial_banner: bool,
) -> Result<String, MailcowError> {
    let mut reader = BufReader::new(stream);
    let mut banner = String::new();
    if read_initial_banner {
        let (code, msg) = read_smtp_response(&mut reader).await?;
        if code != 220 {
            return Err(MailcowError::SmtpRejected { code, message: msg });
        }
        banner = msg;
    }

    let ehlo_domain = cfg
        .from_email
        .split('@')
        .nth(1)
        .filter(|d| !d.is_empty())
        .unwrap_or("candel.app");
    send_cmd_expect(&mut reader, &format!("EHLO {ehlo_domain}\r\n"), &[250]).await?;

    if !cfg.smtp_username.trim().is_empty() && !cfg.smtp_password.is_empty() {
        let mut auth_bytes = Vec::new();
        auth_bytes.push(0u8);
        auth_bytes.extend_from_slice(cfg.smtp_username.trim().as_bytes());
        auth_bytes.push(0u8);
        auth_bytes.extend_from_slice(cfg.smtp_password.as_bytes());
        let encoded = base64::engine::general_purpose::STANDARD.encode(&auth_bytes);
        send_cmd_expect(&mut reader, &format!("AUTH PLAIN {encoded}\r\n"), &[235]).await?;
    }

    if let Some((to_email, mime_body)) = recipient_and_payload {
        let from_addr = sanitize_smtp_addr(&cfg.from_email);
        let to_addr = sanitize_smtp_addr(to_email);
        send_cmd_expect(&mut reader, &format!("MAIL FROM:<{from_addr}>\r\n"), &[250]).await?;
        send_cmd_expect(
            &mut reader,
            &format!("RCPT TO:<{to_addr}>\r\n"),
            &[250, 251, 252],
        )
        .await?;
        send_cmd_expect(&mut reader, "DATA\r\n", &[354]).await?;
        // Dot-stuffing + terminating `\r\n.\r\n`
        let mut body_wire = String::with_capacity(mime_body.len() + 16);
        for line in mime_body.lines() {
            if line.starts_with('.') {
                body_wire.push('.');
            }
            body_wire.push_str(line);
            body_wire.push_str("\r\n");
        }
        body_wire.push_str(".\r\n");
        send_cmd_expect(&mut reader, &body_wire, &[250]).await?;
    }

    // After DATA acceptance, a slow QUIT response does not imply failed delivery.
    let _ = timeout(
        Duration::from_secs(1),
        reader.get_mut().write_all(b"QUIT\r\n"),
    )
    .await;
    Ok(banner)
}

fn sanitize_smtp_addr(addr: &str) -> String {
    addr.chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '<' | '>'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Builds a clean, dark-themed MIME `multipart/alternative` verification email for Candel via Mailcow.
pub fn build_verification_mime_email(
    cfg: &MailcowConfig,
    to_email: &str,
    display_name: &str,
    otp_code: &str,
) -> String {
    let boundary = format!("candel_mc_{}", uuid::Uuid::new_v4().simple());
    let msg_id = format!(
        "<{}@{}>",
        uuid::Uuid::new_v4(),
        cfg.from_email.split('@').nth(1).unwrap_or("candel.app")
    );
    let safe_name: String = display_name
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '<' | '>'))
        .collect();
    let valid_code = otp_code.len() == 6 && otp_code.bytes().all(|c| c.is_ascii_digit());
    let otp_code = if valid_code { otp_code } else { "" };
    let spaced_code = if valid_code {
        format!("{} {}", &otp_code[..3], &otp_code[3..])
    } else {
        otp_code.to_string()
    };

    format!(
        "From: \"{from_name}\" <{from_email}>\r\n\
To: <{to_email}>\r\n\
Subject: {otp_code} is your Candel verification code\r\n\
Message-ID: {msg_id}\r\n\
MIME-Version: 1.0\r\n\
X-Mailer: Candel-Mailcow-Rust/1.8\r\n\
Content-Type: multipart/alternative; boundary=\"{boundary}\"\r\n\
\r\n\
--{boundary}\r\n\
Content-Type: text/plain; charset=\"utf-8\"\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
Hi {safe_name},\r\n\
\r\n\
Your Candel account verification code is: {spaced_code}\r\n\
\r\n\
Enter this code on the same Candel node where you requested it to verify your email.\r\n\
This code expires in 10 minutes.\r\n\
\r\n\
— Candel Security (https://candel.app)\r\n\
\r\n\
--{boundary}\r\n\
Content-Type: text/html; charset=\"utf-8\"\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
<!DOCTYPE html><html><body style=\"margin:0;padding:28px;background:#000000;color:#f5f7fa;font-family:-apple-system,BlinkMacSystemFont,'Inter',Segoe UI,sans-serif;\">\
<div style=\"max-width:460px;margin:0 auto;background:#0a0a0a;border:1px solid #1f2430;border-radius:16px;padding:28px;\">\
<div style=\"font-size:18px;font-weight:700;letter-spacing:-0.02em;margin-bottom:8px;\">Candel <span style=\"color:#b4c5ff;font-size:12px;font-weight:600;margin-left:6px;\">ACCOUNT SECURITY</span></div>\
<p style=\"font-size:14px;color:#a8b0bf;line-height:1.55;margin:0 0 20px;\">Hi {safe_name}, enter the 6-digit verification code on the Candel node where you requested it to verify <b>{to_email}</b>:</p>\
<div style=\"background:#12151e;border:1px solid #2b3347;border-radius:12px;padding:18px;text-align:center;font-family:'JetBrains Mono',monospace;font-size:28px;font-weight:700;letter-spacing:0.18em;color:#b4c5ff;\">{spaced_code}</div>\
<p style=\"font-size:12px;color:#6c7486;margin:18px 0 0;line-height:1.5;\">Expires in 10 minutes. Dispatched via Mailcow SMTP for Candel (https://candel.app).</p>\
</div></body></html>\r\n\
--{boundary}--\r\n",
        from_name = cfg.from_name.chars().filter(|c|!c.is_control() && *c!='"').collect::<String>(),
        from_email = sanitize_smtp_addr(&cfg.from_email),
        to_email = sanitize_smtp_addr(to_email),
        otp_code = otp_code,
        msg_id = msg_id,
        boundary = boundary,
        safe_name = if safe_name.trim().is_empty() { "there".to_owned() } else { safe_name.trim().replace('&', "&amp;") },
        spaced_code = spaced_code,
    )
}

/// Dispatches a 6-digit account verification email through the configured Mailcow SMTP server.
pub async fn send_mailcow_verification_email(
    cfg: &MailcowConfig,
    to_email: &str,
    display_name: &str,
    otp_code: &str,
) -> Result<String, MailcowError> {
    if !cfg.is_ready() {
        return Err(MailcowError::NotConfigured);
    }
    if crate::accounts::normalize_email(to_email).is_err()
        || otp_code.len() != 6
        || !otp_code.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(MailcowError::Connection(
            "invalid verification recipient or code".into(),
        ));
    }
    let mime = build_verification_mime_email(cfg, to_email, display_name, otp_code);
    execute_mailcow_smtp(cfg, Some((to_email, &mime))).await
}

/// Recovery is not a registration code, a login success, or a request to
/// disclose credentials. Never include the one-time value in a URL or subject.
pub async fn send_mailcow_recovery_email(
    cfg: &MailcowConfig,
    to: &str,
    code: &str,
) -> Result<(), MailcowError> {
    if !cfg.is_ready() {
        return Err(MailcowError::NotConfigured);
    }
    let recipient = crate::accounts::normalize_email(to)
        .map_err(|_| MailcowError::Connection("invalid recovery recipient".into()))?;
    if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MailcowError::Connection("invalid recovery code".into()));
    }
    let body=format!("From: <{}>\r\nTo: <{}>\r\nSubject: Candel password recovery\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nA password reset was requested on your Candel node. Enter this code on the same node within 10 minutes.\r\n\r\nRecovery code: {}\r\n\r\nIf you did not request this, do not share the code. Your current password and sessions remain unchanged unless the reset is confirmed.\r\n",sanitize_smtp_addr(&cfg.from_email),recipient,code);
    execute_mailcow_smtp(cfg, Some((&recipient, &body)))
        .await
        .map(|_| ())
}
fn admin_url(raw: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let path = format!(
        "{}/api/v1/get/status/containers",
        url.path().trim_end_matches('/')
    );
    url.set_path(&path);
    Some(url)
}
fn all_containers_running(raw: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Container {
        container: String,
        state: String,
    }
    serde_json::from_slice::<std::collections::BTreeMap<String, Container>>(raw).is_ok_and(
        |items| {
            !items.is_empty()
                && items.iter().all(|(name, c)| {
                    !name.is_empty() && *name == c.container && c.state == "running"
                })
        },
    )
}
fn build_test_email(cfg: &MailcowConfig, to: &str) -> String {
    format!("From: <{}>\r\nTo: <{}>\r\nSubject: Candel mail delivery check\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThis is the delivery check requested by the administrator of your Candel node. It contains no account verification code.\r\n",sanitize_smtp_addr(&cfg.from_email),sanitize_smtp_addr(to))
}
/// Operator-configured connectivity test. SMTP acceptance is not proof of
/// inbox delivery. The optional API check validates its actual status body.
/// Contract: https://github.com/mailcow/mailcow-dockerized/blob/master/data/web/api/openapi.yaml
pub async fn verify_mailcow_connection(
    _http: &reqwest::Client,
    cfg: &MailcowConfig,
    send_test_to: Option<&str>,
) -> Result<MailcowHealthReport, MailcowError> {
    if !cfg.is_ready() {
        return Err(MailcowError::NotConfigured);
    }
    let recipient = send_test_to
        .map(crate::accounts::normalize_email)
        .transpose()
        .map_err(|_| MailcowError::Connection("invalid delivery check recipient".into()))?;
    let payload = recipient.as_ref().map(|to| build_test_email(cfg, to));
    let banner = execute_mailcow_smtp(cfg, recipient.as_deref().zip(payload.as_deref())).await?;
    let authenticated = !cfg.smtp_username.trim().is_empty() && !cfg.smtp_password.is_empty();
    let mut checked = false;
    let mut healthy = false;
    if let (Some(url), Some(key)) = (
        cfg.api_base_url.as_deref().and_then(admin_url),
        cfg.api_key.as_deref().filter(|v| !v.trim().is_empty()),
    ) {
        checked = true;
        // Don't forward the configured admin key across a server redirect.
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| MailcowError::Api("cannot initialize status client".into()))?;
        if let Ok(mut r) = client.get(url).header("X-API-Key", key.trim()).send().await {
            if r.status().is_success() {
                let mut bytes = Vec::new();
                loop {
                    match r.chunk().await {
                        Ok(Some(chunk)) if bytes.len() + chunk.len() <= 128 * 1024 => {
                            bytes.extend_from_slice(&chunk)
                        }
                        Ok(None) => {
                            healthy = all_containers_running(&bytes);
                            break;
                        }
                        _ => break,
                    }
                }
            }
        }
    }
    let mut message = if authenticated {
        "SMTP connection and authentication succeeded."
    } else {
        "SMTP connection succeeded; authentication was not configured."
    }
    .to_owned();
    if recipient.is_some() {
        message.push_str(
            " Mail server accepted the delivery-check message; inbox delivery is not confirmed.",
        );
    }
    Ok(MailcowHealthReport {
        smtp_reachable: true,
        smtp_authenticated: authenticated,
        api_checked: checked,
        api_healthy: healthy,
        server_banner: banner,
        message,
    })
}

async fn execute_mailcow_smtp(
    cfg: &MailcowConfig,
    recipient_and_payload: Option<(&str, &str)>,
) -> Result<String, MailcowError> {
    if !cfg.is_ready() {
        return Err(MailcowError::NotConfigured);
    }
    timeout(
        Duration::from_secs(45),
        smtp_exchange(cfg, recipient_and_payload),
    )
    .await
    .map_err(|_| MailcowError::Connection("SMTP session timed out".into()))?
}
async fn smtp_exchange(
    cfg: &MailcowConfig,
    recipient_and_payload: Option<(&str, &str)>,
) -> Result<String, MailcowError> {
    let host = cfg.smtp_host.trim();
    let addr = format!("{host}:{}", cfg.smtp_port);
    let tcp = timeout(
        Duration::from_secs(10),
        TcpStream::connect((host, cfg.smtp_port)),
    )
    .await
    .map_err(|_| MailcowError::Connection(format!("connection to {addr} timed out")))?
    .map_err(|e| MailcowError::Connection(format!("{addr}: {e}")))?;

    match cfg.tls_mode {
        SmtpTlsMode::Plain => {
            if !tcp.peer_addr().is_ok_and(|p| p.ip().is_loopback()) {
                return Err(MailcowError::Connection(
                    "unencrypted SMTP requires a loopback peer".into(),
                ));
            }
            run_smtp_session(tcp, cfg, recipient_and_payload, true).await
        }
        SmtpTlsMode::ImplicitTls => {
            let connector = build_tls_connector();
            let server_name = ServerName::try_from(host.to_string())
                .map_err(|e| MailcowError::Tls(e.to_string()))?;
            let tls_stream = timeout(Duration::from_secs(10), connector.connect(server_name, tcp))
                .await
                .map_err(|_| MailcowError::Tls("SMTPS handshake timed out".into()))?
                .map_err(|e| MailcowError::Tls(e.to_string()))?;
            run_smtp_session(tls_stream, cfg, recipient_and_payload, true).await
        }
        SmtpTlsMode::StartTls => {
            let mut reader = BufReader::new(tcp);
            let (code, banner) = read_smtp_response(&mut reader).await?;
            if code != 220 {
                return Err(MailcowError::SmtpRejected {
                    code,
                    message: banner,
                });
            }
            send_cmd_expect(&mut reader, "EHLO candel.app\r\n", &[250]).await?;
            send_cmd_expect(&mut reader, "STARTTLS\r\n", &[220]).await?;
            let raw_tcp = reader.into_inner();
            let connector = build_tls_connector();
            let server_name = ServerName::try_from(host.to_string())
                .map_err(|e| MailcowError::Tls(e.to_string()))?;
            let tls_stream = timeout(
                Duration::from_secs(10),
                connector.connect(server_name, raw_tcp),
            )
            .await
            .map_err(|_| MailcowError::Tls("STARTTLS upgrade timed out".into()))?
            .map_err(|e| MailcowError::Tls(e.to_string()))?;
            let _ = run_smtp_session(tls_stream, cfg, recipient_and_payload, false).await?;
            Ok(banner)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn configuration_and_masks_do_not_claim_unconfigured_mail_or_reveal_credentials() {
        let mut cfg = MailcowConfig {
            enabled: true,
            smtp_host: "127.0.0.1".into(),
            smtp_port: 2525,
            tls_mode: SmtpTlsMode::Plain,
            smtp_username: String::new(),
            smtp_password: String::new(),
            from_name: "Fixture".into(),
            from_email: "sender@example.test".into(),
            api_base_url: None,
            api_key: None,
        };
        assert!(cfg.is_ready());
        assert_eq!(mask_token("short"), "********");
        assert_eq!(mask_token("12345678"), "********");
        assert_eq!(mask_token(""), "");
        cfg.smtp_host = "smtp.example.test".into();
        assert!(!cfg.is_ready());
        cfg.tls_mode = SmtpTlsMode::StartTls;
        assert!(cfg.is_ready());
        cfg.smtp_username = "mailer".into();
        assert!(!cfg.is_ready());
        cfg.smtp_password = "fixture".into();
        assert!(cfg.is_ready());
        cfg.from_email.clear();
        assert!(!cfg.is_ready());
        assert!(admin_url("http://mailer.example.test").is_none());
        assert!(admin_url("https://user:fixture@mailer.example.test").is_none());
        let probe = build_test_email(&cfg, "recipient@example.test");
        assert!(probe.contains("Subject: Candel mail delivery check") && !probe.contains("842910"));
        assert!(!all_containers_running(b"null"));
        assert!(!all_containers_running(
            br#"{"postfix":{"container":"postfix","state":"exited"}}"#
        ));
        assert!(all_containers_running(
            br#"{"postfix":{"container":"postfix","state":"running"}}"#
        ));
    }
    #[tokio::test]
    async fn smtp_consumes_valid_multiline_replies_and_rejects_malformed_without_panics() {
        for (msg, ok) in [
            (b"250-example\r\n250 OK\r\n".as_slice(), true),
            (b"250-hello\r\n550 failed\r\n".as_slice(), false),
            ("2\u{20ac}0 text\r\n".as_bytes(), false),
            (b"250short\r\n".as_slice(), false),
        ] {
            let mut r = BufReader::new(msg);
            assert_eq!(read_smtp_response(&mut r).await.is_ok(), ok);
        }
    }

    #[tokio::test]
    async fn mailcow_smtp_client_authenticates_and_delivers_multipart_otp_email() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server_task = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(socket);
            reader
                .get_mut()
                .write_all(b"220 mail.candel.app ESMTP Postfix (Mailcow)\r\n")
                .await
                .unwrap();

            let mut received_data = String::new();
            let mut in_data = false;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 {
                    break;
                }
                if in_data {
                    if line == ".\r\n" || line == ".\n" {
                        in_data = false;
                        reader
                            .get_mut()
                            .write_all(b"250 2.0.0 Ok: queued as CANDEL123\r\n")
                            .await
                            .unwrap();
                    } else {
                        received_data.push_str(&line);
                    }
                    continue;
                }
                let upper = line.to_uppercase();
                if upper.starts_with("EHLO") {
                    reader
                        .get_mut()
                        .write_all(b"250-mail.candel.app\r\n250 AUTH PLAIN LOGIN\r\n")
                        .await
                        .unwrap();
                } else if upper.starts_with("AUTH PLAIN") {
                    reader
                        .get_mut()
                        .write_all(b"235 2.7.0 Authentication successful\r\n")
                        .await
                        .unwrap();
                } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") {
                    reader
                        .get_mut()
                        .write_all(b"250 2.1.0 Ok\r\n")
                        .await
                        .unwrap();
                } else if upper.starts_with("DATA") {
                    in_data = true;
                    reader
                        .get_mut()
                        .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                        .await
                        .unwrap();
                } else if upper.starts_with("QUIT") {
                    reader
                        .get_mut()
                        .write_all(b"221 2.0.0 Bye\r\n")
                        .await
                        .unwrap();
                    break;
                }
            }
            received_data
        });

        let cfg = MailcowConfig {
            enabled: true,
            smtp_host: "127.0.0.1".into(),
            smtp_port: port,
            tls_mode: SmtpTlsMode::Plain,
            smtp_username: "noreply@candel.app".into(),
            smtp_password: "super-secret-mailcow-pass".into(),
            from_name: "Candel Security".into(),
            from_email: "noreply@candel.app".into(),
            api_base_url: None,
            api_key: None,
        };

        let banner = send_mailcow_verification_email(&cfg, "trader@example.com", "Mahan", "492817")
            .await
            .unwrap();
        assert!(banner.contains("Mailcow"));

        let delivered = server_task.await.unwrap();
        assert!(delivered.contains("492 817"));
        assert!(delivered.contains("Subject: 492817 is your Candel verification code"));
    }
}
