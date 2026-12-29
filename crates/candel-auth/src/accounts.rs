// Candel (https://candel.app) — Copyright (C) 2026 MahanYTT
// Licensed under GNU AGPL-3.0-or-later. See LICENSE and NOTICE.

//! Account registration, PBKDF-HMAC-SHA256 password hashing, 6-digit Mailcow OTP verification,
//! session token management, and user profile preferences.

use crate::mailcow::MailcowConfig;
use candel_store::atomic_file;
use ring::pbkdf2;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    num::NonZeroU32,
    path::{Path, PathBuf},
};
use thiserror::Error;
use uuid::Uuid;

const LEGACY_ITERATIONS: u32 = 100_000;
const PASSWORD_PREFIX: &str = "pbkdf2-sha256:600000:";
const PASSWORD_ITERATIONS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const MAX_SESSIONS_PER_USER: usize = 8;
const MAX_AUTH_BYTES: usize = 16 * 1024 * 1024;
const OTP_TTL_MS: i64 = 10 * 60 * 1000; // 10 minutes
const MAX_OTP_ATTEMPTS: u8 = 5;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("invalid email address")]
    InvalidEmail,
    #[error("password must be at least 8 characters")]
    WeakPassword,
    #[error("an account with this email already exists — sign in instead")]
    EmailAlreadyExists,
    #[error("invalid email or password")]
    InvalidCredentials,
    #[error("email verification required — check your inbox for the 6-digit Mailcow code")]
    EmailNotVerified,
    #[error("verification code expired — click Resend Code")]
    OtpExpired,
    #[error("too many incorrect attempts — click Resend Code to generate a fresh code")]
    TooManyOtpAttempts,
    #[error("verification email recently requested; wait one minute before resending")]
    ResendCooldown,
    #[error("invalid or expired password recovery code")]
    InvalidRecovery,
    #[error("incorrect 6-digit verification code")]
    InvalidOtpCode,
    #[error("session expired or unauthorized")]
    Unauthorized,
    #[error("{0}")]
    InvalidInput(&'static str),
    #[error("storage error: {0}")]
    Storage(String),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserAccount {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub handle: String,
    pub avatar_color: String,
    pub timezone: String,
    pub sync_server_url: Option<String>,
    pub email_verified: bool,
    pub created_at_ms: i64,
    pub verified_at_ms: Option<i64>,
    password_salt_hex: String,
    password_hash_hex: String,
    pending_otp_hash: Option<String>,
    pending_otp_expires_ms: Option<i64>,
    pending_otp_attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password_recovery: Option<RecoveryChallenge>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryChallenge {
    salt: String,
    hash: String,
    issued_at_ms: i64,
    expires_at_ms: i64,
    attempts: u8,
    window_started_ms: i64,
    issued_in_window: u8,
}
impl std::fmt::Debug for UserAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserAccount")
            .field("id", &self.id)
            .field("email_verified", &self.email_verified)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicUserProfile {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub handle: String,
    pub avatar_color: String,
    pub timezone: String,
    pub sync_server_url: Option<String>,
    pub email_verified: bool,
    pub created_at_ms: i64,
    pub verified_at_ms: Option<i64>,
}

impl UserAccount {
    pub fn to_public(&self) -> PublicUserProfile {
        PublicUserProfile {
            id: self.id,
            email: self.email.clone(),
            display_name: self.display_name.clone(),
            handle: self.handle.clone(),
            avatar_color: self.avatar_color.clone(),
            timezone: self.timezone.clone(),
            sync_server_url: self.sync_server_url.clone(),
            email_verified: self.email_verified,
            created_at_ms: self.created_at_ms,
            verified_at_ms: self.verified_at_ms,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum StoredSession {
    Expiring {
        email: String,
        issued_at_ms: i64,
        expires_at_ms: i64,
    },
    Legacy(String),
}
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct PersistedAuthDb {
    users: BTreeMap<String, UserAccount>,
    sessions: BTreeMap<String, StoredSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_session_hash: Option<String>,
    #[serde(default, skip_serializing)]
    active_session_token: Option<String>,
    // Do not save an operator's inherited SMTP secret on first registration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mailcow: Option<MailcowConfig>,
}
#[derive(Debug, Clone)]
pub struct AccountManager {
    path: PathBuf,
    local_active_profile: bool,
}
impl AccountManager {
    /// Local desktop mode remembers only the hash of the active session.
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            local_active_profile: true,
        }
    }
    /// Bearer sessions on a daemon never change another client's active user.
    pub fn server(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            local_active_profile: false,
        }
    }
    fn storage(e: impl std::fmt::Display) -> AuthError {
        AuthError::Storage(e.to_string())
    }
    fn writer(&self) -> Result<File, AuthError> {
        atomic_file::lock(&self.path).map_err(Self::storage)
    }
    fn load_db(&self) -> Result<PersistedAuthDb, AuthError> {
        let Some(raw) =
            atomic_file::read_bounded(&self.path, MAX_AUTH_BYTES).map_err(Self::storage)?
        else {
            return Ok(PersistedAuthDb::default());
        };
        let mut db: PersistedAuthDb = serde_json::from_slice(&raw).map_err(|_| {
            AuthError::Storage(
                "saved accounts could not be decoded; original was not changed".into(),
            )
        })?;
        let now = now_ms();
        db.sessions.retain(|_,r| matches!(r,StoredSession::Expiring{issued_at_ms,expires_at_ms,..}
            if *issued_at_ms<=now && now<*expires_at_ms && *expires_at_ms<=issued_at_ms.saturating_add(SESSION_TTL_MS)));
        db.active_session_token = None;
        if db
            .active_session_hash
            .as_ref()
            .is_some_and(|h| !db.sessions.contains_key(h))
        {
            db.active_session_hash = None;
        }
        Ok(db)
    }
    fn save_db(&self, db: &PersistedAuthDb) -> Result<(), AuthError> {
        let raw = serde_json::to_vec(db).map_err(Self::storage)?;
        if raw.len() > MAX_AUTH_BYTES {
            return Err(Self::storage("account store size limit exceeded"));
        }
        atomic_file::replace(&self.path, &raw).map_err(Self::storage)
    }
    pub fn check_storage(&self) -> Result<(), AuthError> {
        self.load_db().map(|_| ())
    }
    pub fn try_mailcow_config(&self) -> Result<MailcowConfig, AuthError> {
        Ok(self.load_db()?.mailcow.unwrap_or_default())
    }
    pub fn mailcow_config(&self) -> MailcowConfig {
        self.try_mailcow_config().unwrap_or_else(|_| MailcowConfig {
            enabled: false,
            ..Default::default()
        })
    }
    pub fn update_mailcow_config(
        &self,
        mut incoming: MailcowConfig,
        keep_existing_secrets_if_blank: bool,
    ) -> Result<MailcowConfig, AuthError> {
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if keep_existing_secrets_if_blank {
            if incoming.smtp_password.trim().is_empty() {
                incoming.smtp_password = db
                    .mailcow
                    .as_ref()
                    .cloned()
                    .unwrap_or_default()
                    .smtp_password;
            }
            if incoming
                .api_key
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            {
                incoming.api_key = db.mailcow.as_ref().cloned().unwrap_or_default().api_key;
            }
        }
        if incoming.enabled && !incoming.is_ready() {
            return Err(AuthError::InvalidInput(
                "Mail server settings are incomplete or not permitted; no change saved",
            ));
        }
        db.mailcow = Some(incoming.clone());
        self.save_db(&db)?;
        Ok(incoming)
    }

    fn session_user(
        db: &PersistedAuthDb,
        hash: &str,
    ) -> Result<(PublicUserProfile, i64), AuthError> {
        let Some(StoredSession::Expiring {
            email,
            expires_at_ms,
            ..
        }) = db.sessions.get(hash)
        else {
            return Err(AuthError::Unauthorized);
        };
        let user = db
            .users
            .get(email)
            .filter(|u| u.email_verified)
            .ok_or(AuthError::Unauthorized)?;
        Ok((user.to_public(), *expires_at_ms))
    }
    pub fn session_profile(&self, token: &str) -> Result<(PublicUserProfile, i64), AuthError> {
        if !valid_token(token) {
            return Err(AuthError::Unauthorized);
        }
        Self::session_user(&self.load_db()?, &sha256_hex(token.as_bytes()))
    }
    pub fn active_profile(&self) -> Option<PublicUserProfile> {
        if !self.local_active_profile {
            return None;
        }
        let db = self.load_db().ok()?;
        Self::session_user(&db, db.active_session_hash.as_deref()?)
            .ok()
            .map(|(p, _)| p)
    }
    fn issue_session(&self, db: &mut PersistedAuthDb, email: String) -> String {
        let now = now_ms();
        let mut prior: Vec<_> = db
            .sessions
            .iter()
            .filter_map(|(h, r)| match r {
                StoredSession::Expiring {
                    email: e,
                    issued_at_ms,
                    ..
                } if e == &email => Some((*issued_at_ms, h.clone())),
                _ => None,
            })
            .collect();
        prior.sort();
        let remove = prior
            .len()
            .saturating_add(1)
            .saturating_sub(MAX_SESSIONS_PER_USER);
        for (_, hash) in prior.into_iter().take(remove) {
            db.sessions.remove(&hash);
        }
        let token = format!(
            "cdl_sess_{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        let hash = sha256_hex(token.as_bytes());
        db.sessions.insert(
            hash.clone(),
            StoredSession::Expiring {
                email,
                issued_at_ms: now,
                expires_at_ms: now + SESSION_TTL_MS,
            },
        );
        if self.local_active_profile {
            db.active_session_hash = Some(hash);
        }
        token
    }
    /// Registers a new account (or refreshes OTP for an unverified pending registration)
    /// and returns `(PublicUserProfile, plain_6_digit_otp_for_mailcow)`.
    pub fn register_pending(
        &self,
        email_raw: &str,
        display_name_raw: &str,
        password: &str,
    ) -> Result<(PublicUserProfile, String), AuthError> {
        let email = normalize_email(email_raw)?;
        if password.len() > 1024 {
            return Err(AuthError::InvalidInput("password exceeds maximum length"));
        }
        if display_name_raw.len() > 160 || display_name_raw.chars().any(char::is_control) {
            return Err(AuthError::InvalidInput("invalid display name"));
        }
        if password.chars().count() < 8 {
            return Err(AuthError::WeakPassword);
        }

        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if let Some(existing) = db.users.get_mut(&email) {
            if existing.email_verified {
                return Err(AuthError::EmailAlreadyExists);
            }
            let now = now_ms();
            if existing.pending_otp_expires_ms.is_some_and(|exp| exp > now) {
                if !password_matches(
                    password,
                    &existing.password_salt_hex,
                    &existing.password_hash_hex,
                ) {
                    return Err(AuthError::EmailAlreadyExists);
                }
                let code = refresh_pending_otp(existing, now)?;
                let profile = existing.to_public();
                self.save_db(&db)?;
                return Ok((profile, code));
            }
        }

        let salt_hex = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let pass_hash = hash_password(password, &salt_hex);
        let otp_code = generate_6_digit_otp();
        let otp_hash = sha256_hex(format!("{salt_hex}:{otp_code}").as_bytes());
        let now = now_ms();

        let display_name = if display_name_raw.trim().is_empty() {
            email.split('@').next().unwrap_or("Trader").to_string()
        } else {
            display_name_raw.trim().to_string()
        };
        let handle = display_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .to_lowercase();

        let user = UserAccount {
            id: Uuid::new_v4(),
            email: email.clone(),
            display_name,
            handle: if handle.is_empty() {
                "trader".into()
            } else {
                handle
            },
            avatar_color: "#b4c5ff".into(),
            timezone: "UTC".into(),
            sync_server_url: None,
            email_verified: false,
            created_at_ms: now,
            verified_at_ms: None,
            password_salt_hex: salt_hex,
            password_hash_hex: pass_hash,
            pending_otp_hash: Some(otp_hash),
            pending_otp_expires_ms: Some(now + OTP_TTL_MS),
            pending_otp_attempts: 0,
            password_recovery: None,
        };

        let pub_prof = user.to_public();
        db.users.insert(email, user);
        self.save_db(&db)?;
        Ok((pub_prof, otp_code))
    }

    /// Generates a fresh 6-digit verification OTP for an existing account.
    pub fn regenerate_otp(
        &self,
        email_raw: &str,
    ) -> Result<(PublicUserProfile, String), AuthError> {
        let email = normalize_email(email_raw)?;
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        let user = db
            .users
            .get_mut(&email)
            .ok_or(AuthError::InvalidCredentials)?;
        if user.email_verified {
            return Err(AuthError::EmailAlreadyExists);
        }
        let otp_code = refresh_pending_otp(user, now_ms())?;
        let prof = user.to_public();
        self.save_db(&db)?;
        Ok((prof, otp_code))
    }

    /// Verifies the 6-digit Mailcow OTP code, marks the account verified, and starts an authenticated session.
    pub fn verify_email_otp(
        &self,
        email_raw: &str,
        code_raw: &str,
    ) -> Result<(PublicUserProfile, String), AuthError> {
        let email = normalize_email(email_raw)?;
        let code = code_raw.trim();
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AuthError::InvalidOtpCode);
        }

        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        let user = db
            .users
            .get_mut(&email)
            .ok_or(AuthError::InvalidCredentials)?;

        if user.email_verified {
            return Err(AuthError::InvalidOtpCode);
        }
        if user.pending_otp_attempts >= MAX_OTP_ATTEMPTS {
            return Err(AuthError::TooManyOtpAttempts);
        }
        let now = now_ms();
        let exp = user.pending_otp_expires_ms.unwrap_or(0);
        if now >= exp {
            return Err(AuthError::OtpExpired);
        }

        let expected = user.pending_otp_hash.clone().unwrap_or_default();
        let candidate = sha256_hex(format!("{}:{code}", user.password_salt_hex).as_bytes());
        if !constant_time_eq(expected.as_bytes(), candidate.as_bytes()) {
            user.pending_otp_attempts += 1;
            self.save_db(&db)?;
            return Err(AuthError::InvalidOtpCode);
        }

        user.email_verified = true;
        user.verified_at_ms = Some(now);
        user.pending_otp_hash = None;
        user.pending_otp_expires_ms = None;
        user.pending_otp_attempts = 0;
        let prof = user.to_public();

        let token = self.issue_session(&mut db, email);
        self.save_db(&db)?;
        Ok((prof, token))
    }

    pub fn login(
        &self,
        email_raw: &str,
        password: &str,
    ) -> Result<(PublicUserProfile, String), AuthError> {
        let email = normalize_email(email_raw)?;
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if password.is_empty() || password.len() > 1024 {
            return Err(AuthError::InvalidCredentials);
        }
        let user = db
            .users
            .get_mut(&email)
            .ok_or(AuthError::InvalidCredentials)?;
        if !password_matches(password, &user.password_salt_hex, &user.password_hash_hex) {
            return Err(AuthError::InvalidCredentials);
        }
        if !user.email_verified {
            return Err(AuthError::EmailNotVerified);
        }
        if !user.password_hash_hex.starts_with(PASSWORD_PREFIX) {
            user.password_hash_hex = hash_password(password, &user.password_salt_hex);
        }
        let prof = user.to_public();
        let token = self.issue_session(&mut db, email);
        self.save_db(&db)?;
        Ok((prof, token))
    }

    /// Prepare a separate, one-time email challenge for a verified local
    /// account. Ineligible, unknown and throttled requests are indistinguishable
    /// to the public endpoint. A caller may use the returned code only to send
    /// the purpose-specific message to this account's registered mailbox.
    pub fn request_password_recovery(
        &self,
        raw: &str,
    ) -> Result<Option<(String, String)>, AuthError> {
        let Ok(email) = normalize_email(raw) else {
            return Ok(None);
        };
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        let Some(user) = db.users.get_mut(&email).filter(|u| u.email_verified) else {
            return Ok(None);
        };
        let now = now_ms();
        let mut window = now;
        let mut sent = 1;
        if let Some(old) = user.password_recovery.as_ref() {
            if now < old.issued_at_ms || now.saturating_sub(old.issued_at_ms) < 60_000 {
                return Ok(None);
            }
            if now.saturating_sub(old.window_started_ms) < 60 * 60 * 1000 {
                if old.issued_in_window >= 3 {
                    return Ok(None);
                }
                window = old.window_started_ms;
                sent = old.issued_in_window + 1;
            }
        }
        let code = format!("{:08}", Uuid::new_v4().as_u128() % 100_000_000);
        let salt = format!("candel-password-recovery-v1:{}", Uuid::new_v4().simple());
        user.password_recovery = Some(RecoveryChallenge {
            hash: hash_password(&code, &salt),
            salt,
            issued_at_ms: now,
            expires_at_ms: now + OTP_TTL_MS,
            attempts: 0,
            window_started_ms: window,
            issued_in_window: sent,
        });
        self.save_db(&db)?;
        Ok(Some((email, code)))
    }

    /// Does not create a login session. All old sessions for this account are
    /// revoked in the very same atomic write as the password and OTP change.
    pub fn confirm_password_recovery(
        &self,
        email_raw: &str,
        code_raw: &str,
        new_password: &str,
    ) -> Result<(), AuthError> {
        let email = normalize_email(email_raw).map_err(|_| AuthError::InvalidRecovery)?;
        let code = code_raw.trim();
        if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AuthError::InvalidRecovery);
        }
        if new_password.len() > 1024 || new_password.chars().count() < 8 {
            return Err(AuthError::WeakPassword);
        }
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        let user = db
            .users
            .get_mut(&email)
            .filter(|u| u.email_verified)
            .ok_or(AuthError::InvalidRecovery)?;
        let challenge = user
            .password_recovery
            .as_mut()
            .ok_or(AuthError::InvalidRecovery)?;
        let now = now_ms();
        if now < challenge.issued_at_ms
            || now >= challenge.expires_at_ms
            || challenge.attempts >= MAX_OTP_ATTEMPTS
        {
            return Err(AuthError::InvalidRecovery);
        }
        if !password_matches(code, &challenge.salt, &challenge.hash) {
            challenge.attempts += 1;
            self.save_db(&db)?;
            return Err(AuthError::InvalidRecovery);
        }
        user.password_recovery = None;
        user.pending_otp_hash = None;
        user.pending_otp_expires_ms = None;
        user.pending_otp_attempts = 0;
        user.password_salt_hex = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        user.password_hash_hex = hash_password(new_password, &user.password_salt_hex);
        db.sessions.retain(|_, s| match s {
            StoredSession::Expiring { email: owner, .. } | StoredSession::Legacy(owner) => {
                owner != &email
            }
        });
        if db
            .active_session_hash
            .as_ref()
            .is_some_and(|h| !db.sessions.contains_key(h))
        {
            db.active_session_hash = None;
        }
        self.save_db(&db)
    }

    pub fn update_active_profile(
        &self,
        display_name: Option<String>,
        timezone: Option<String>,
        sync_server_url: Option<String>,
        avatar_color: Option<String>,
    ) -> Result<PublicUserProfile, AuthError> {
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if !self.local_active_profile {
            return Err(AuthError::Unauthorized);
        }
        let hash = db
            .active_session_hash
            .as_deref()
            .ok_or(AuthError::Unauthorized)?;
        let (profile, _) = Self::session_user(&db, hash)?;
        let email = profile.email;
        let user = db.users.get_mut(&email).ok_or(AuthError::Unauthorized)?;

        if let Some(name) = display_name.filter(|s| !s.trim().is_empty()) {
            user.display_name = name.trim().to_string();
        }
        if let Some(tz) = timezone.filter(|s| !s.trim().is_empty()) {
            user.timezone = tz.trim().to_string();
        }
        if let Some(url) = sync_server_url {
            user.sync_server_url = if url.trim().is_empty() {
                None
            } else {
                Some(url.trim().to_string())
            };
        }
        if let Some(col) = avatar_color.filter(|s| s.starts_with('#')) {
            user.avatar_color = col;
        }
        let prof = user.to_public();
        self.save_db(&db)?;
        Ok(prof)
    }

    pub fn logout(&self) -> Result<(), AuthError> {
        if !self.local_active_profile {
            return Err(AuthError::Unauthorized);
        }
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if let Some(hash) = db.active_session_hash.take() {
            db.sessions.remove(&hash);
        }
        self.save_db(&db)
    }
    pub fn revoke_session(&self, token: &str) -> Result<(), AuthError> {
        if !valid_token(token) {
            return Err(AuthError::Unauthorized);
        }
        let hash = sha256_hex(token.as_bytes());
        let _lock = self.writer()?;
        let mut db = self.load_db()?;
        if db.sessions.remove(&hash).is_none() {
            return Err(AuthError::Unauthorized);
        }
        if db.active_session_hash.as_ref() == Some(&hash) {
            db.active_session_hash = None;
        }
        self.save_db(&db)
    }
}

fn refresh_pending_otp(user: &mut UserAccount, now: i64) -> Result<String, AuthError> {
    if user.email_verified {
        return Err(AuthError::EmailAlreadyExists);
    }
    if user
        .pending_otp_expires_ms
        .is_some_and(|exp| now < exp.saturating_sub(OTP_TTL_MS - 60_000))
    {
        return Err(AuthError::ResendCooldown);
    }
    let code = generate_6_digit_otp();
    user.pending_otp_hash = Some(sha256_hex(
        format!("{}:{code}", user.password_salt_hex).as_bytes(),
    ));
    user.pending_otp_expires_ms = Some(now + OTP_TTL_MS);
    user.pending_otp_attempts = 0;
    Ok(code)
}
fn valid_token(raw: &str) -> bool {
    raw.strip_prefix("cdl_sess_")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
pub(crate) fn normalize_email(raw: &str) -> Result<String, AuthError> {
    let s = raw.trim().to_ascii_lowercase();
    let (local, domain) = s.split_once('@').ok_or(AuthError::InvalidEmail)?;
    if s.len() > 254
        || local.is_empty()
        || local.len() > 64
        || !domain.contains('.')
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == 0x60 || b".!#$%&'*+-/=?^_{|}~".contains(&b))
        || !domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(AuthError::InvalidEmail);
    }
    Ok(s)
}
fn hash_password(password: &str, salt_hex: &str) -> String {
    let mut derived = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        PASSWORD_ITERATIONS,
        salt_hex.as_bytes(),
        password.as_bytes(),
        &mut derived,
    );
    format!("{PASSWORD_PREFIX}{}", bytes_to_hex(&derived))
}
fn password_matches(password: &str, salt_hex: &str, stored: &str) -> bool {
    if let Some(raw) = stored.strip_prefix(PASSWORD_PREFIX) {
        if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        let mut hash = [0; 32];
        for (i, b) in hash.iter_mut().enumerate() {
            let Ok(n) = u8::from_str_radix(&raw[2 * i..2 * i + 2], 16) else {
                return false;
            };
            *b = n;
        }
        return pbkdf2::verify(
            pbkdf2::PBKDF2_HMAC_SHA256,
            PASSWORD_ITERATIONS,
            salt_hex.as_bytes(),
            password.as_bytes(),
            &hash,
        )
        .is_ok();
    }
    // Compatibility only: never generate a new registration with the old format.
    stored.len() == 64
        && constant_time_eq(
            stored.as_bytes(),
            legacy_password_hash(password, salt_hex).as_bytes(),
        )
}

fn legacy_password_hash(password: &str, salt: &str) -> String {
    let mut state = {
        let mut h = Sha256::new();
        h.update(salt.as_bytes());
        h.update(b":candel-auth-v1:");
        h.update(password.as_bytes());
        h.finalize()
    };
    for round in 1..LEGACY_ITERATIONS {
        let mut h = Sha256::new();
        h.update(state);
        h.update(round.to_le_bytes());
        h.update(password.as_bytes());
        state = h.finalize();
    }
    bytes_to_hex(&state)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    bytes_to_hex(&h.finalize())
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn generate_6_digit_otp() -> String {
    let u = Uuid::new_v4().as_u128();
    let n = ((u % 900_000) + 100_000) as u32;
    format!("{n:06}")
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn recovery_is_separate_one_time_and_revokes_only_that_accounts_sessions() {
        let dir = std::env::temp_dir().join(format!("candel-recovery-test-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("accounts.json");
        let mgr = AccountManager::server(&path);
        let email = "fixture@example.test";
        let old = "old fixture password";
        let new = "new fixture password";
        assert!(mgr
            .request_password_recovery("missing@example.test")
            .unwrap()
            .is_none());
        let (_, otp) = mgr.register_pending(email, "Fixture", old).unwrap();
        assert!(mgr.request_password_recovery(email).unwrap().is_none());
        let (_, browser) = mgr.verify_email_otp(email, &otp).unwrap();
        let (_, native) = mgr.login(email, old).unwrap();
        let other = "other@example.test";
        let (_, other_otp) = mgr.register_pending(other, "Other", old).unwrap();
        let (_, other_token) = mgr.verify_email_otp(other, &other_otp).unwrap();
        let (mailbox, code) = mgr.request_password_recovery(email).unwrap().unwrap();
        assert_eq!(mailbox, email);
        assert_eq!(code.len(), 8);
        assert!(mgr.request_password_recovery(email).unwrap().is_none());
        assert!(matches!(
            mgr.confirm_password_recovery(email, &otp, new),
            Err(AuthError::InvalidRecovery)
        ));
        let wrong = if code == "00000000" {
            "11111111"
        } else {
            "00000000"
        };
        assert!(mgr.confirm_password_recovery(email, wrong, new).is_err());
        let resumed = AccountManager::server(&path);
        resumed
            .confirm_password_recovery(email, &code, new)
            .unwrap();
        assert!(resumed
            .confirm_password_recovery(email, &code, new)
            .is_err());
        assert!(
            resumed.session_profile(&browser).is_err() && resumed.session_profile(&native).is_err()
        );
        assert!(resumed.login(email, old).is_err() && resumed.login(email, new).is_ok());
        assert!(resumed.session_profile(&other_token).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn exhausted_and_expired_recovery_challenges_never_change_passwords() {
        let dir =
            std::env::temp_dir().join(format!("candel-recovery-expiry-test-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let mgr = AccountManager::server(dir.join("accounts.json"));
        let email = "fixture@example.test";
        let old = "one fixture password";
        let new = "another fixture password";
        let (_, otp) = mgr.register_pending(email, "Fixture", old).unwrap();
        let (_, token) = mgr.verify_email_otp(email, &otp).unwrap();
        let (_, code) = mgr.request_password_recovery(email).unwrap().unwrap();
        let wrong = if code == "00000000" {
            "11111111"
        } else {
            "00000000"
        };
        for _ in 0..MAX_OTP_ATTEMPTS {
            assert!(mgr.confirm_password_recovery(email, wrong, new).is_err());
        }
        assert!(mgr.confirm_password_recovery(email, &code, new).is_err());
        let mut db = mgr.load_db().unwrap();
        let r = db
            .users
            .get_mut(email)
            .unwrap()
            .password_recovery
            .as_mut()
            .unwrap();
        r.issued_at_ms = now_ms() - OTP_TTL_MS - 1;
        r.expires_at_ms = now_ms() - 1;
        r.attempts = 0;
        mgr.save_db(&db).unwrap();
        assert!(mgr.confirm_password_recovery(email, &code, new).is_err());
        assert!(mgr.login(email, old).is_ok() && mgr.session_profile(&token).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn account_registration_otp_verification_and_login_flow() {
        let tmp = std::env::temp_dir().join(format!("candel_auth_test_{}.json", Uuid::new_v4()));
        let mgr = AccountManager::new(&tmp);

        let (prof, otp) = mgr
            .register_pending("Trader@Candel.app", "Mahan", "StrongPass!2026")
            .unwrap();
        assert_eq!(prof.email, "trader@candel.app");
        assert!(!prof.email_verified);
        assert_eq!(otp.len(), 6);

        // Login before email verification must be blocked
        let pre_login = mgr.login("trader@candel.app", "StrongPass!2026");
        assert!(matches!(pre_login, Err(AuthError::EmailNotVerified)));

        // Wrong OTP rejected
        assert!(matches!(
            mgr.verify_email_otp(
                "trader@candel.app",
                if otp == "000000" { "111111" } else { "000000" }
            ),
            Err(AuthError::InvalidOtpCode)
        ));

        // Correct OTP activates account & starts session
        let (verified, tok) = mgr.verify_email_otp("trader@candel.app", &otp).unwrap();
        assert!(verified.email_verified);
        assert!(tok.starts_with("cdl_sess_"));

        mgr.logout().unwrap();
        assert!(mgr.active_profile().is_none());

        let (logged_in, _) = mgr.login("trader@candel.app", "StrongPass!2026").unwrap();
        assert_eq!(logged_in.display_name, "Mahan");

        let _ = fs::remove_file(&tmp);
    }
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("candel-auth-regression-{}", Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> PathBuf {
            self.0.join("accounts.json")
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn bearer_sessions_are_scoped_revocable_expiring_and_never_cleartext_on_disk() {
        let d = TempDir::new();
        let path = d.path();
        let a = AccountManager::server(&path);
        let (_, otp) = a
            .register_pending("one@example.test", "Test One", "new fixture password")
            .unwrap();
        let (_, t1) = a.verify_email_otp("one@example.test", &otp).unwrap();
        let (_, t2) = a.login("one@example.test", "new fixture password").unwrap();
        assert_ne!(t1, t2);
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains(&t1));
        assert!(!disk.contains(&t2));
        assert!(!disk.contains("new fixture password"));
        assert!(!disk.contains("active_session_token"));
        let restarted = AccountManager::server(&path);
        assert!(restarted.active_profile().is_none());
        assert_eq!(
            restarted.session_profile(&t1).unwrap().0.email,
            "one@example.test"
        );
        restarted.revoke_session(&t1).unwrap();
        assert!(matches!(
            a.session_profile(&t1),
            Err(AuthError::Unauthorized)
        ));
        assert!(a.session_profile(&t2).is_ok());
        let mut db = a.load_db().unwrap();
        if let Some(StoredSession::Expiring { expires_at_ms, .. }) =
            db.sessions.get_mut(&sha256_hex(t2.as_bytes()))
        {
            *expires_at_ms = now_ms() - 1;
        }
        a.save_db(&db).unwrap();
        assert!(matches!(
            restarted.session_profile(&t2),
            Err(AuthError::Unauthorized)
        ));
        assert!(restarted.regenerate_otp("one@example.test").is_err());
    }
    #[test]
    fn corrupt_or_future_accounts_are_not_reset_by_any_mutation() {
        let d = TempDir::new();
        let p = d.path();
        let a = AccountManager::new(&p);
        for saved in [
            b"invalid".as_slice(),
            br#"{"users":{},"sessions":{},"future":2}"#,
        ] {
            fs::write(&p, saved).unwrap();
            assert!(a.check_storage().is_err());
            assert!(matches!(
                a.register_pending("new@example.test", "Test", "fixture password"),
                Err(AuthError::Storage(_))
            ));
            assert_eq!(fs::read(&p).unwrap(), saved);
        }
    }
    #[test]
    fn verified_legacy_accounts_migrate_on_success_only_and_old_timeless_sessions_expire() {
        let d = TempDir::new();
        let p = d.path();
        let a = AccountManager::new(&p);
        let (old, otp) = a
            .register_pending("old@example.test", "Original", "old fixture password")
            .unwrap();
        let (_, old_token) = a.verify_email_otp("old@example.test", &otp).unwrap();
        let mut db: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        let user = &mut db["users"]["old@example.test"];
        let salt = user["password_salt_hex"].as_str().unwrap().to_string();
        user["password_hash_hex"] = legacy_password_hash("old fixture password", &salt).into();
        db["sessions"] = serde_json::json!({sha256_hex(old_token.as_bytes()):"old@example.test"});
        db["active_session_token"] = old_token.clone().into();
        db.as_object_mut().unwrap().remove("active_session_hash");
        fs::write(&p, serde_json::to_vec(&db).unwrap()).unwrap();
        assert!(a.session_profile(&old_token).is_err());
        let before = fs::read(&p).unwrap();
        assert!(a.login("old@example.test", "wrong fixture").is_err());
        assert_eq!(fs::read(&p).unwrap(), before);
        let (profile, new_token) = a.login("old@example.test", "old fixture password").unwrap();
        assert_eq!(profile.id, old.id);
        assert_eq!(profile.display_name, "Original");
        assert!(a.session_profile(&new_token).is_ok());
        assert_eq!(AccountManager::new(&p).active_profile().unwrap().id, old.id);
        let after = fs::read_to_string(&p).unwrap();
        assert!(after.contains(PASSWORD_PREFIX));
        assert!(!after.contains(&old_token));
        assert!(!after.contains(&new_token));
    }
    #[test]
    fn a_pending_registration_keeps_its_identity_and_rate_limits_reissue() {
        let d = TempDir::new();
        let a = AccountManager::server(d.path());
        let (p, otp) = a
            .register_pending("pending@example.test", "Original", "first test password")
            .unwrap();
        assert!(matches!(
            a.register_pending("pending@example.test", "Replace", "different password"),
            Err(AuthError::EmailAlreadyExists)
        ));
        assert!(matches!(
            a.regenerate_otp("pending@example.test"),
            Err(AuthError::ResendCooldown)
        ));
        assert!(matches!(
            a.verify_email_otp("pending@example.test", &format!("code: {otp}")),
            Err(AuthError::InvalidOtpCode)
        ));
        let verified = a.verify_email_otp("pending@example.test", &otp).unwrap().0;
        assert_eq!(verified.id, p.id);
        assert_eq!(verified.display_name, "Original");
    }
}
