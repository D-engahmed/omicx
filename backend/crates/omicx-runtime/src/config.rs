use std::fmt;
use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use thiserror::Error;
use url::Url;

pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

const DEV_DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
const DEV_DEFAULT_CORS_ORIGINS: &[&str] = &[
    "https://localhost:5173",
    "https://127.0.0.1:5173",
    "http://localhost:5174",
    "http://127.0.0.1:5174",
];
const DEV_DEFAULT_PUBLIC_URL: &str = "https://localhost:5173";
const DEV_DEFAULT_EMAIL_SMTP_URL: &str = "smtp://127.0.0.1:1025";
const DEV_DEFAULT_EMAIL_FROM: &str = "OMICX <no-reply@omicx.local>";
const DEV_DEFAULT_EMAIL_PAYLOAD_KEY_ID: &str = "dev-key-v1";
// 32-byte development-only placeholder: ASCII "0123456789abcdef0123456789abcdef".
// Production refuses to start unless both key material and key ID are supplied.
const DEV_DEFAULT_EMAIL_PAYLOAD_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
const DEV_DEFAULT_CHANNEL_CREDENTIAL_KEY_ID: &str = "dev-channel-key-v1";
// Development-only placeholder key, rejected in production unless replaced.
const DEV_DEFAULT_CHANNEL_CREDENTIAL_KEY: &str = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
const DEV_DEFAULT_WHATSAPP_APP_SECRET: &str = "dev-whatsapp-app-secret-change-me";
const DEV_DEFAULT_WHATSAPP_VERIFY_TOKEN: &str = "dev-whatsapp-verify-token-change-me";
const DEV_DEFAULT_WHATSAPP_GRAPH_API_VERSION: &str = "v23.0";
const DEV_DEFAULT_SESSION_IDLE_SECONDS: u64 = 30 * 60;
const DEV_DEFAULT_SESSION_ABSOLUTE_SECONDS: u64 = 12 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Pretty,
    Json,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

fn invalid(name: &'static str, reason: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        name,
        reason: reason.into(),
    }
}

fn lookup_optional(lookup: EnvLookup<'_>, key: &str) -> Option<String> {
    lookup(key)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn required(lookup: EnvLookup<'_>, key: &'static str) -> Result<String, ConfigError> {
    lookup_optional(lookup, key).ok_or(ConfigError::Missing(key))
}

fn parse_u64(
    lookup: EnvLookup<'_>,
    key: &'static str,
    default: Option<u64>,
    minimum: u64,
) -> Result<u64, ConfigError> {
    let raw = match lookup_optional(lookup, key) {
        Some(value) => value,
        None => match default {
            Some(value) => return Ok(value),
            None => return Err(ConfigError::Missing(key)),
        },
    };

    let value = raw
        .parse::<u64>()
        .map_err(|_| invalid(key, "expected a positive integer"))?;

    if value < minimum {
        return Err(invalid(
            key,
            format!("expected an integer greater than or equal to {minimum}"),
        ));
    }

    Ok(value)
}

fn parse_u32(
    lookup: EnvLookup<'_>,
    key: &'static str,
    default: u64,
    minimum: u32,
) -> Result<u32, ConfigError> {
    let value = parse_u64(lookup, key, Some(default), u64::from(minimum))?;
    u32::try_from(value).map_err(|_| invalid(key, "value is too large"))
}

fn validate_postgres_url_named(raw: &str, name: &'static str) -> Result<String, ConfigError> {
    let parsed = Url::parse(raw)
        .map_err(|_| invalid(name, "expected a valid postgres:// or postgresql:// URL"))?;

    if !matches!(parsed.scheme(), "postgres" | "postgresql") {
        return Err(invalid(name, "expected a postgres:// or postgresql:// URL"));
    }

    if parsed.host_str().is_none() {
        return Err(invalid(name, "URL must include a host"));
    }

    if parsed.path().trim_matches('/').is_empty() {
        return Err(invalid(name, "URL must include a database name"));
    }

    Ok(raw.to_owned())
}

fn validate_postgres_url(raw: &str) -> Result<String, ConfigError> {
    validate_postgres_url_named(raw, "DATABASE_URL")
}

fn validate_redis_url(raw: &str) -> Result<String, ConfigError> {
    let parsed = Url::parse(raw)
        .map_err(|_| invalid("REDIS_URL", "expected a valid redis:// or rediss:// URL"))?;

    if !matches!(parsed.scheme(), "redis" | "rediss") {
        return Err(invalid("REDIS_URL", "expected a redis:// or rediss:// URL"));
    }

    if parsed.host_str().is_none() {
        return Err(invalid("REDIS_URL", "URL must include a host"));
    }

    Ok(raw.to_owned())
}

fn validate_cors_origin(origin: &str) -> Result<String, ConfigError> {
    let parsed = Url::parse(origin).map_err(|_| {
        invalid(
            "CORS_ALLOWED_ORIGINS",
            "each entry must be a valid http:// or https:// origin",
        )
    })?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid(
            "CORS_ALLOWED_ORIGINS",
            "each entry must use http:// or https://",
        ));
    }

    if parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(invalid(
            "CORS_ALLOWED_ORIGINS",
            "entries must be origins without credentials, paths, queries, or fragments",
        ));
    }

    let origin = parsed.origin().ascii_serialization();
    if origin == "null" {
        return Err(invalid(
            "CORS_ALLOWED_ORIGINS",
            "each entry must be a valid http:// or https:// origin",
        ));
    }

    Ok(origin)
}

fn parse_cors_origins(raw: &str) -> Result<Vec<String>, ConfigError> {
    let mut origins = Vec::new();

    for candidate in raw.split(',') {
        let candidate = candidate.trim();
        if candidate.is_empty() {
            continue;
        }

        let origin = validate_cors_origin(candidate)?;
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }

    if origins.is_empty() {
        return Err(invalid(
            "CORS_ALLOWED_ORIGINS",
            "at least one origin is required",
        ));
    }

    Ok(origins)
}

fn validate_public_url(raw: &str) -> Result<String, ConfigError> {
    let parsed = Url::parse(raw).map_err(|_| {
        invalid(
            "APP_PUBLIC_URL",
            "expected a valid http:// or https:// origin",
        )
    })?;

    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err(invalid(
            "APP_PUBLIC_URL",
            "expected an origin without credentials, paths, queries, or fragments",
        ));
    }

    let origin = parsed.origin().ascii_serialization();
    if origin == "null" {
        return Err(invalid(
            "APP_PUBLIC_URL",
            "expected a valid http:// or https:// origin",
        ));
    }

    Ok(origin)
}

fn validate_smtp_url(raw: &str, environment: Environment) -> Result<String, ConfigError> {
    let parsed = Url::parse(raw)
        .map_err(|_| invalid("EMAIL_SMTP_URL", "expected a valid smtp:// or smtps:// URL"))?;

    if !matches!(parsed.scheme(), "smtp" | "smtps") {
        return Err(invalid(
            "EMAIL_SMTP_URL",
            "expected a valid smtp:// or smtps:// URL",
        ));
    }

    if parsed.host_str().is_none() {
        return Err(invalid("EMAIL_SMTP_URL", "URL must include a host"));
    }

    if parsed.fragment().is_some() {
        return Err(invalid("EMAIL_SMTP_URL", "URL must not include a fragment"));
    }

    if environment == Environment::Production {
        let tls_required = parsed
            .query_pairs()
            .any(|(key, value)| key == "tls" && value == "required");
        let implicit_tls = parsed.scheme() == "smtps";
        let unsupported_query = parsed
            .query_pairs()
            .any(|(key, value)| key != "tls" || (value != "required" && value != "opportunistic"));
        if unsupported_query || (!implicit_tls && !tls_required) {
            return Err(invalid(
                "EMAIL_SMTP_URL",
                "production SMTP requires smtps:// or smtp:// with tls=required",
            ));
        }
    }

    Ok(raw.to_owned())
}

fn validate_email_from(raw: &str) -> Result<String, ConfigError> {
    let value = raw.trim();

    if value.len() > 320
        || !value.contains('@')
        || value.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(invalid(
            "EMAIL_FROM",
            "expected a sender identity containing an email address",
        ));
    }

    Ok(value.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggingConfig {
    pub environment: Environment,
    pub format: LogFormat,
}

impl LoggingConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let environment = match lookup_optional(lookup, "APP_ENV")
            .unwrap_or_else(|| "development".to_owned())
            .to_ascii_lowercase()
            .as_str()
        {
            "development" => Environment::Development,
            "production" => Environment::Production,
            _ => {
                return Err(invalid("APP_ENV", "expected development or production"));
            }
        };

        let format =
            match lookup_optional(lookup, "LOG_FORMAT").map(|value| value.to_ascii_lowercase()) {
                Some(value) if value == "pretty" => LogFormat::Pretty,
                Some(value) if value == "json" => LogFormat::Json,
                Some(_) => return Err(invalid("LOG_FORMAT", "expected pretty or json")),
                None if environment == Environment::Production => LogFormat::Json,
                None => LogFormat::Pretty,
            };

        if environment == Environment::Production && format != LogFormat::Json {
            return Err(invalid(
                "LOG_FORMAT",
                "must be json when APP_ENV=production",
            ));
        }

        Ok(Self {
            environment,
            format,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
    pub connect_timeout_seconds: u64,
}

impl fmt::Debug for DatabaseConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DatabaseConfig")
            .field("url", &"<redacted>")
            .field("max_connections", &self.max_connections)
            .field("connect_timeout_seconds", &self.connect_timeout_seconds)
            .finish()
    }
}

impl DatabaseConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_env_named("DATABASE_URL")
    }

    pub fn from_env_named(url_key: &'static str) -> Result<Self, ConfigError> {
        Self::from_lookup_named(&|key| std::env::var(key).ok(), url_key)
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        Self::from_lookup_named(lookup, "DATABASE_URL")
    }

    fn from_lookup_named(
        lookup: EnvLookup<'_>,
        url_key: &'static str,
    ) -> Result<Self, ConfigError> {
        let raw_url = required(lookup, url_key)?;
        let url = if url_key == "DATABASE_URL" {
            validate_postgres_url(&raw_url)?
        } else {
            validate_postgres_url_named(&raw_url, url_key)?
        };
        let max_connections = parse_u32(lookup, "DATABASE_MAX_CONNECTIONS", 10, 1)?;
        let connect_timeout_seconds =
            parse_u64(lookup, "DATABASE_CONNECT_TIMEOUT_SECONDS", Some(5), 1)?;

        Ok(Self {
            url,
            max_connections,
            connect_timeout_seconds,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct CacheConfig {
    pub url: String,
    pub connect_timeout_seconds: u64,
}

impl fmt::Debug for CacheConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CacheConfig")
            .field("url", &"<redacted>")
            .field("connect_timeout_seconds", &self.connect_timeout_seconds)
            .finish()
    }
}

impl CacheConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let url = validate_redis_url(&required(lookup, "REDIS_URL")?)?;
        let connect_timeout_seconds =
            parse_u64(lookup, "REDIS_CONNECT_TIMEOUT_SECONDS", Some(2), 1)?;

        Ok(Self {
            url,
            connect_timeout_seconds,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EmailConfig {
    pub smtp_url: String,
    pub from: String,
    pub timeout_seconds: u64,
}

impl fmt::Debug for EmailConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EmailConfig")
            .field("smtp_url", &"<redacted>")
            .field("from", &self.from)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

impl EmailConfig {
    pub fn from_env(environment: Environment) -> Result<Self, ConfigError> {
        Self::from_lookup(environment, &|key| std::env::var(key).ok())
    }

    pub fn from_lookup(
        environment: Environment,
        lookup: EnvLookup<'_>,
    ) -> Result<Self, ConfigError> {
        let smtp_url = match lookup_optional(lookup, "EMAIL_SMTP_URL") {
            Some(value) => value,
            None if environment == Environment::Production => {
                return Err(ConfigError::Missing("EMAIL_SMTP_URL"));
            }
            None => DEV_DEFAULT_EMAIL_SMTP_URL.to_owned(),
        };
        let smtp_url = validate_smtp_url(&smtp_url, environment)?;

        let from = match lookup_optional(lookup, "EMAIL_FROM") {
            Some(value) => value,
            None if environment == Environment::Production => {
                return Err(ConfigError::Missing("EMAIL_FROM"));
            }
            None => DEV_DEFAULT_EMAIL_FROM.to_owned(),
        };
        let from = validate_email_from(&from)?;

        let timeout_seconds = parse_u64(lookup, "EMAIL_SMTP_TIMEOUT_SECONDS", Some(10), 1)?;

        Ok(Self {
            smtp_url,
            from,
            timeout_seconds,
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EmailPayloadKeyConfig {
    pub key_id: String,
    pub key: [u8; 32],
}

impl fmt::Debug for EmailPayloadKeyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EmailPayloadKeyConfig")
            .field("key_id", &self.key_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl EmailPayloadKeyConfig {
    pub fn from_env(environment: Environment) -> Result<Self, ConfigError> {
        Self::from_lookup(environment, &|key| std::env::var(key).ok())
    }

    pub fn from_lookup(
        environment: Environment,
        lookup: EnvLookup<'_>,
    ) -> Result<Self, ConfigError> {
        let production = environment == Environment::Production;
        let key_id = match lookup_optional(lookup, "EMAIL_PAYLOAD_ENCRYPTION_KEY_ID") {
            Some(value) => value,
            None if production => {
                return Err(ConfigError::Missing("EMAIL_PAYLOAD_ENCRYPTION_KEY_ID"));
            }
            None => DEV_DEFAULT_EMAIL_PAYLOAD_KEY_ID.to_owned(),
        };
        if key_id.is_empty()
            || key_id.len() > 64
            || !key_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(invalid(
                "EMAIL_PAYLOAD_ENCRYPTION_KEY_ID",
                "expected 1-64 ASCII letters, digits, dot, underscore, or hyphen",
            ));
        }

        let raw_key = match lookup_optional(lookup, "EMAIL_PAYLOAD_ENCRYPTION_KEY") {
            Some(value) => value,
            None if production => {
                return Err(ConfigError::Missing("EMAIL_PAYLOAD_ENCRYPTION_KEY"));
            }
            None => DEV_DEFAULT_EMAIL_PAYLOAD_KEY.to_owned(),
        };
        let decoded = BASE64_STANDARD.decode(raw_key.as_bytes()).map_err(|_| {
            invalid(
                "EMAIL_PAYLOAD_ENCRYPTION_KEY",
                "expected a base64-encoded 32-byte key",
            )
        })?;
        let key: [u8; 32] = decoded.try_into().map_err(|_| {
            invalid(
                "EMAIL_PAYLOAD_ENCRYPTION_KEY",
                "expected a base64-encoded 32-byte key",
            )
        })?;

        Ok(Self { key_id, key })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChannelCredentialKeyConfig {
    pub key_id: String,
    pub key: [u8; 32],
}

impl fmt::Debug for ChannelCredentialKeyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChannelCredentialKeyConfig")
            .field("key_id", &self.key_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl ChannelCredentialKeyConfig {
    pub fn from_env(environment: Environment) -> Result<Self, ConfigError> {
        Self::from_lookup(environment, &|key| std::env::var(key).ok())
    }

    pub fn from_lookup(
        environment: Environment,
        lookup: EnvLookup<'_>,
    ) -> Result<Self, ConfigError> {
        let production = environment == Environment::Production;
        let key_id = match lookup_optional(lookup, "CHANNEL_CREDENTIALS_KEY_ID") {
            Some(value) => value,
            None if production => {
                return Err(ConfigError::Missing("CHANNEL_CREDENTIALS_KEY_ID"));
            }
            None => DEV_DEFAULT_CHANNEL_CREDENTIAL_KEY_ID.to_owned(),
        };
        if key_id.is_empty()
            || key_id.len() > 64
            || !key_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(invalid(
                "CHANNEL_CREDENTIALS_KEY_ID",
                "expected 1-64 ASCII letters, digits, dot, underscore, or hyphen",
            ));
        }

        let raw_key = match lookup_optional(lookup, "CHANNEL_CREDENTIALS_KEY") {
            Some(value) => value,
            None if production => return Err(ConfigError::Missing("CHANNEL_CREDENTIALS_KEY")),
            None => DEV_DEFAULT_CHANNEL_CREDENTIAL_KEY.to_owned(),
        };
        let decoded = BASE64_STANDARD.decode(raw_key.as_bytes()).map_err(|_| {
            invalid(
                "CHANNEL_CREDENTIALS_KEY",
                "expected a base64-encoded 32-byte key",
            )
        })?;
        let key: [u8; 32] = decoded.try_into().map_err(|_| {
            invalid(
                "CHANNEL_CREDENTIALS_KEY",
                "expected a base64-encoded 32-byte key",
            )
        })?;

        Ok(Self { key_id, key })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct WhatsAppConfig {
    pub app_secret: String,
    pub verify_token: String,
    pub graph_api_version: String,
}

impl fmt::Debug for WhatsAppConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WhatsAppConfig")
            .field("app_secret", &"<redacted>")
            .field("verify_token", &"<redacted>")
            .field("graph_api_version", &self.graph_api_version)
            .finish()
    }
}

impl WhatsAppConfig {
    pub fn from_env(environment: Environment) -> Result<Self, ConfigError> {
        Self::from_lookup(environment, &|key| std::env::var(key).ok())
    }

    pub fn from_lookup(
        environment: Environment,
        lookup: EnvLookup<'_>,
    ) -> Result<Self, ConfigError> {
        let production = environment == Environment::Production;
        let app_secret = match lookup_optional(lookup, "WHATSAPP_APP_SECRET") {
            Some(value) => value,
            None if production => return Err(ConfigError::Missing("WHATSAPP_APP_SECRET")),
            None => DEV_DEFAULT_WHATSAPP_APP_SECRET.to_owned(),
        };
        if app_secret.len() < 8
            || app_secret.len() > 256
            || !app_secret
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !byte.is_ascii_whitespace())
        {
            return Err(invalid(
                "WHATSAPP_APP_SECRET",
                "expected 8-256 visible ASCII characters without whitespace",
            ));
        }

        let verify_token = match lookup_optional(lookup, "WHATSAPP_VERIFY_TOKEN") {
            Some(value) => value,
            None if production => return Err(ConfigError::Missing("WHATSAPP_VERIFY_TOKEN")),
            None => DEV_DEFAULT_WHATSAPP_VERIFY_TOKEN.to_owned(),
        };
        if verify_token.len() < 8
            || verify_token.len() > 128
            || !verify_token
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !byte.is_ascii_whitespace())
        {
            return Err(invalid(
                "WHATSAPP_VERIFY_TOKEN",
                "expected 8-128 visible ASCII characters without whitespace",
            ));
        }

        let graph_api_version = lookup_optional(lookup, "WHATSAPP_GRAPH_API_VERSION")
            .unwrap_or_else(|| DEV_DEFAULT_WHATSAPP_GRAPH_API_VERSION.to_owned());
        if graph_api_version.len() > 16
            || !graph_api_version.starts_with('v')
            || !graph_api_version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.')
        {
            return Err(invalid(
                "WHATSAPP_GRAPH_API_VERSION",
                "expected a Graph API version such as v23.0",
            ));
        }

        Ok(Self {
            app_secret,
            verify_token,
            graph_api_version,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhatsAppProviderMode {
    Simulated,
    Meta,
}

impl WhatsAppProviderMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Simulated => "simulated",
            Self::Meta => "meta",
        }
    }
}

fn parse_whatsapp_provider_mode(
    environment: Environment,
    lookup: EnvLookup<'_>,
) -> Result<WhatsAppProviderMode, ConfigError> {
    let production = environment == Environment::Production;
    match lookup_optional(lookup, "WHATSAPP_PROVIDER_MODE") {
        Some(value) if value == "meta" => Ok(WhatsAppProviderMode::Meta),
        Some(value) if value == "simulated" && !production => Ok(WhatsAppProviderMode::Simulated),
        Some(_) if production => Err(invalid(
            "WHATSAPP_PROVIDER_MODE",
            "expected meta when APP_ENV=production",
        )),
        Some(_) => Err(invalid(
            "WHATSAPP_PROVIDER_MODE",
            "expected simulated or meta",
        )),
        None if production => Err(ConfigError::Missing("WHATSAPP_PROVIDER_MODE")),
        None => Ok(WhatsAppProviderMode::Simulated),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub logging: LoggingConfig,
    pub database: DatabaseConfig,
    pub cache: CacheConfig,
    pub shutdown_grace_seconds: u64,
}

impl RuntimeConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let logging = LoggingConfig::from_lookup(lookup)?;
        let database = DatabaseConfig::from_lookup(lookup)?;
        let cache = CacheConfig::from_lookup(lookup)?;
        let shutdown_grace_seconds = parse_u64(lookup, "SHUTDOWN_GRACE_SECONDS", Some(10), 1)?;

        Ok(Self {
            logging,
            database,
            cache,
            shutdown_grace_seconds,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiConfig {
    pub runtime: RuntimeConfig,
    pub bind_addr: SocketAddr,
    pub cors_allowed_origins: Vec<String>,
    pub request_timeout_seconds: u64,
    pub public_url: String,
    pub session_idle_timeout_seconds: u64,
    pub session_absolute_timeout_seconds: u64,
    pub email: EmailConfig,
    pub email_payload_key: EmailPayloadKeyConfig,
    pub channel_credential_key: ChannelCredentialKeyConfig,
    pub whatsapp: WhatsAppConfig,
    pub realtime_heartbeat_seconds: u64,
    pub realtime_idle_timeout_seconds: u64,
    pub realtime_reconcile_interval_seconds: u64,
    pub realtime_max_connections: u64,
    pub realtime_max_connections_per_membership: u64,
}

impl ApiConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let runtime = RuntimeConfig::from_lookup(lookup)?;

        let bind_addr = match lookup_optional(lookup, "API_BIND_ADDR") {
            Some(raw) => raw.parse::<SocketAddr>().map_err(|_| {
                invalid("API_BIND_ADDR", "expected a valid host:port socket address")
            })?,
            None if runtime.logging.environment == Environment::Production => {
                return Err(ConfigError::Missing("API_BIND_ADDR"));
            }
            None => DEV_DEFAULT_BIND_ADDR
                .parse::<SocketAddr>()
                .expect("development default bind address is valid"),
        };

        let cors_allowed_origins = match lookup_optional(lookup, "CORS_ALLOWED_ORIGINS") {
            Some(raw) => parse_cors_origins(&raw)?,
            None if runtime.logging.environment == Environment::Production => {
                return Err(ConfigError::Missing("CORS_ALLOWED_ORIGINS"));
            }
            None => parse_cors_origins(&DEV_DEFAULT_CORS_ORIGINS.join(","))?,
        };

        let request_timeout_seconds = parse_u64(lookup, "REQUEST_TIMEOUT_SECONDS", Some(30), 1)?;

        let production = runtime.logging.environment == Environment::Production;
        let public_url = match lookup_optional(lookup, "APP_PUBLIC_URL") {
            Some(raw) => validate_public_url(&raw)?,
            None if production => return Err(ConfigError::Missing("APP_PUBLIC_URL")),
            None => validate_public_url(DEV_DEFAULT_PUBLIC_URL)?,
        };
        if production && !public_url.starts_with("https://") {
            return Err(invalid(
                "APP_PUBLIC_URL",
                "must use https:// when APP_ENV=production",
            ));
        }

        let session_idle_timeout_seconds = if production {
            parse_u64(lookup, "SESSION_IDLE_TIMEOUT_SECONDS", None, 60)?
        } else {
            parse_u64(
                lookup,
                "SESSION_IDLE_TIMEOUT_SECONDS",
                Some(DEV_DEFAULT_SESSION_IDLE_SECONDS),
                60,
            )?
        };
        let session_absolute_timeout_seconds = if production {
            parse_u64(lookup, "SESSION_ABSOLUTE_TIMEOUT_SECONDS", None, 60)?
        } else {
            parse_u64(
                lookup,
                "SESSION_ABSOLUTE_TIMEOUT_SECONDS",
                Some(DEV_DEFAULT_SESSION_ABSOLUTE_SECONDS),
                60,
            )?
        };
        if session_idle_timeout_seconds >= session_absolute_timeout_seconds {
            return Err(invalid(
                "SESSION_IDLE_TIMEOUT_SECONDS",
                "must be less than SESSION_ABSOLUTE_TIMEOUT_SECONDS",
            ));
        }

        let email = EmailConfig::from_lookup(runtime.logging.environment, lookup)?;
        let email_payload_key =
            EmailPayloadKeyConfig::from_lookup(runtime.logging.environment, lookup)?;
        let channel_credential_key =
            ChannelCredentialKeyConfig::from_lookup(runtime.logging.environment, lookup)?;
        let whatsapp = WhatsAppConfig::from_lookup(runtime.logging.environment, lookup)?;
        let realtime_heartbeat_seconds =
            parse_u64(lookup, "REALTIME_HEARTBEAT_SECONDS", Some(25), 5)?;
        let realtime_idle_timeout_seconds =
            parse_u64(lookup, "REALTIME_IDLE_TIMEOUT_SECONDS", Some(90), 15)?;
        let realtime_reconcile_interval_seconds =
            parse_u64(lookup, "REALTIME_RECONCILE_INTERVAL_SECONDS", Some(15), 1)?;
        let realtime_max_connections =
            parse_u64(lookup, "REALTIME_MAX_CONNECTIONS", Some(1024), 1)?;
        let realtime_max_connections_per_membership = parse_u64(
            lookup,
            "REALTIME_MAX_CONNECTIONS_PER_MEMBERSHIP",
            Some(5),
            1,
        )?;

        Ok(Self {
            runtime,
            bind_addr,
            cors_allowed_origins,
            request_timeout_seconds,
            public_url,
            session_idle_timeout_seconds,
            session_absolute_timeout_seconds,
            email,
            email_payload_key,
            channel_credential_key,
            whatsapp,
            realtime_heartbeat_seconds,
            realtime_idle_timeout_seconds,
            realtime_reconcile_interval_seconds,
            realtime_max_connections,
            realtime_max_connections_per_membership,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerConfig {
    pub runtime: RuntimeConfig,
    pub public_url: String,
    pub email: EmailConfig,
    pub email_payload_key: EmailPayloadKeyConfig,
    pub channel_credential_key: ChannelCredentialKeyConfig,
    pub whatsapp: WhatsAppConfig,
    pub whatsapp_provider_mode: WhatsAppProviderMode,
    pub poll_interval_milliseconds: u64,
    pub outbox_lease_seconds: u64,
    pub outbox_batch_size: u32,
    pub outbox_retention_days: u32,
    pub whatsapp_outbound_batch_size: u32,
    pub whatsapp_outbound_lease_seconds: u64,
    pub whatsapp_request_timeout_seconds: u64,
}

impl WorkerConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_runtime(runtime: RuntimeConfig) -> Result<Self, ConfigError> {
        let environment = runtime.logging.environment;
        let lookup = |key: &str| std::env::var(key).ok();
        let public_url = parse_public_url(environment, &lookup)?;
        let email = EmailConfig::from_env(environment)?;
        let email_payload_key = EmailPayloadKeyConfig::from_env(environment)?;
        let channel_credential_key = ChannelCredentialKeyConfig::from_env(environment)?;
        let whatsapp = WhatsAppConfig::from_env(environment)?;
        let whatsapp_provider_mode = parse_whatsapp_provider_mode(environment, &lookup)?;
        Self::assemble(
            runtime,
            public_url,
            email,
            email_payload_key,
            channel_credential_key,
            whatsapp,
            whatsapp_provider_mode,
            &lookup,
        )
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let runtime = RuntimeConfig::from_lookup(lookup)?;
        let environment = runtime.logging.environment;
        let public_url = parse_public_url(environment, lookup)?;
        let email = EmailConfig::from_lookup(environment, lookup)?;
        let email_payload_key = EmailPayloadKeyConfig::from_lookup(environment, lookup)?;
        let channel_credential_key = ChannelCredentialKeyConfig::from_lookup(environment, lookup)?;
        let whatsapp = WhatsAppConfig::from_lookup(environment, lookup)?;
        let whatsapp_provider_mode = parse_whatsapp_provider_mode(environment, lookup)?;
        Self::assemble(
            runtime,
            public_url,
            email,
            email_payload_key,
            channel_credential_key,
            whatsapp,
            whatsapp_provider_mode,
            lookup,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        runtime: RuntimeConfig,
        public_url: String,
        email: EmailConfig,
        email_payload_key: EmailPayloadKeyConfig,
        channel_credential_key: ChannelCredentialKeyConfig,
        whatsapp: WhatsAppConfig,
        whatsapp_provider_mode: WhatsAppProviderMode,
        lookup: EnvLookup<'_>,
    ) -> Result<Self, ConfigError> {
        let whatsapp_outbound_lease_seconds =
            parse_u64(lookup, "WHATSAPP_OUTBOUND_LEASE_SECONDS", Some(60), 5)?;
        let whatsapp_request_timeout_seconds =
            parse_u64(lookup, "WHATSAPP_REQUEST_TIMEOUT_SECONDS", Some(10), 1)?;
        // A lease shorter than or equal to the provider request timeout lets
        // another worker reap and retry a send while the first request is
        // still in flight, which risks duplicate customer messages.
        if whatsapp_outbound_lease_seconds <= whatsapp_request_timeout_seconds {
            return Err(invalid(
                "WHATSAPP_OUTBOUND_LEASE_SECONDS",
                "must be greater than WHATSAPP_REQUEST_TIMEOUT_SECONDS",
            ));
        }
        Ok(Self {
            runtime,
            public_url,
            email,
            email_payload_key,
            channel_credential_key,
            whatsapp,
            whatsapp_provider_mode,
            poll_interval_milliseconds: parse_u64(
                lookup,
                "OUTBOX_POLL_INTERVAL_MS",
                Some(1_000),
                100,
            )?,
            outbox_lease_seconds: parse_u64(lookup, "OUTBOX_LEASE_SECONDS", Some(60), 5)?,
            outbox_batch_size: parse_u32(lookup, "OUTBOX_BATCH_SIZE", 10, 1)?,
            outbox_retention_days: parse_u32(lookup, "OUTBOX_RETENTION_DAYS", 7, 1)?,
            whatsapp_outbound_batch_size: parse_u32(lookup, "WHATSAPP_OUTBOUND_BATCH_SIZE", 10, 1)?,
            whatsapp_outbound_lease_seconds,
            whatsapp_request_timeout_seconds,
        })
    }
}

fn parse_public_url(
    environment: Environment,
    lookup: EnvLookup<'_>,
) -> Result<String, ConfigError> {
    let production = environment == Environment::Production;
    let public_url = match lookup_optional(lookup, "APP_PUBLIC_URL") {
        Some(raw) => validate_public_url(&raw)?,
        None if production => return Err(ConfigError::Missing("APP_PUBLIC_URL")),
        None => validate_public_url(DEV_DEFAULT_PUBLIC_URL)?,
    };
    if production && !public_url.starts_with("https://") {
        return Err(invalid(
            "APP_PUBLIC_URL",
            "must use https:// when APP_ENV=production",
        ));
    }
    Ok(public_url)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn config_map() -> HashMap<String, String> {
        HashMap::from([
            (
                "DATABASE_URL".to_owned(),
                "postgres://omicx:super_secret_db_password@127.0.0.1:55432/omicx".to_owned(),
            ),
            (
                "REDIS_URL".to_owned(),
                "redis://:super_secret_redis_password@127.0.0.1:55433/0".to_owned(),
            ),
        ])
    }

    fn parse_api(overrides: &[(&str, &str)]) -> Result<ApiConfig, ConfigError> {
        let mut map = config_map();
        for (key, value) in overrides {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
        ApiConfig::from_lookup(&|key| map.get(key).cloned())
    }

    #[test]
    fn development_defaults_are_typed_and_secrets_are_not_debug_printed() {
        let config = parse_api(&[]).expect("valid development configuration");

        assert_eq!(config.runtime.logging.environment, Environment::Development);
        assert_eq!(config.runtime.logging.format, LogFormat::Pretty);
        assert_eq!(config.bind_addr, "127.0.0.1:8080".parse().unwrap());
        assert_eq!(config.request_timeout_seconds, 30);
        assert_eq!(config.runtime.shutdown_grace_seconds, 10);
        assert_eq!(config.cors_allowed_origins.len(), 4);
        assert_eq!(config.public_url, "https://localhost:5173");
        assert_eq!(config.session_idle_timeout_seconds, 1_800);
        assert_eq!(config.session_absolute_timeout_seconds, 43_200);
        assert_eq!(config.email.smtp_url, "smtp://127.0.0.1:1025");
        assert_eq!(config.email.timeout_seconds, 10);

        let debug = format!("{config:?}");
        assert!(!debug.contains("super_secret_db_password"));
        assert!(!debug.contains("super_secret_redis_password"));
        assert!(debug.contains("<redacted>"));

        let config = parse_api(&[(
            "EMAIL_SMTP_URL",
            "smtps://user:smtp_secret_password@smtp.example.test:465",
        )])
        .expect("valid development SMTP configuration");
        let debug = format!("{config:?}");
        assert!(!debug.contains("smtp_secret_password"));
        assert!(debug.contains("<redacted>"));
    }

    fn production_overrides() -> Vec<(&'static str, &'static str)> {
        vec![
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
            ("APP_PUBLIC_URL", "https://app.omicx.example"),
            ("SESSION_IDLE_TIMEOUT_SECONDS", "1200"),
            ("SESSION_ABSOLUTE_TIMEOUT_SECONDS", "28800"),
            ("EMAIL_SMTP_URL", "smtps://smtp.example.test:465"),
            ("EMAIL_FROM", "OMICX <no-reply@omicx.example>"),
            ("EMAIL_PAYLOAD_ENCRYPTION_KEY_ID", "prod-key-v1"),
            (
                "EMAIL_PAYLOAD_ENCRYPTION_KEY",
                "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=",
            ),
            ("CHANNEL_CREDENTIALS_KEY_ID", "prod-channel-key-v1"),
            (
                "CHANNEL_CREDENTIALS_KEY",
                "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=",
            ),
            ("WHATSAPP_APP_SECRET", "prod_whatsapp_app_secret_value"),
            ("WHATSAPP_VERIFY_TOKEN", "prod_whatsapp_verify_token"),
            ("WHATSAPP_PROVIDER_MODE", "meta"),
        ]
    }

    #[test]
    fn production_requires_explicit_bind_cors_public_url_sessions_email_and_json_logs() {
        let error = parse_api(&[("APP_ENV", "production")]).unwrap_err();
        assert_eq!(error, ConfigError::Missing("API_BIND_ADDR"));

        let error =
            parse_api(&[("APP_ENV", "production"), ("API_BIND_ADDR", "0.0.0.0:8080")]).unwrap_err();
        assert_eq!(error, ConfigError::Missing("CORS_ALLOWED_ORIGINS"));

        let error = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
        ])
        .unwrap_err();
        assert_eq!(error, ConfigError::Missing("APP_PUBLIC_URL"));

        let error = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
            ("APP_PUBLIC_URL", "https://app.omicx.example"),
        ])
        .unwrap_err();
        assert_eq!(error, ConfigError::Missing("SESSION_IDLE_TIMEOUT_SECONDS"));

        let error = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
            ("APP_PUBLIC_URL", "https://app.omicx.example"),
            ("SESSION_IDLE_TIMEOUT_SECONDS", "1200"),
        ])
        .unwrap_err();
        assert_eq!(
            error,
            ConfigError::Missing("SESSION_ABSOLUTE_TIMEOUT_SECONDS")
        );

        let error = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
            ("APP_PUBLIC_URL", "https://app.omicx.example"),
            ("SESSION_IDLE_TIMEOUT_SECONDS", "1200"),
            ("SESSION_ABSOLUTE_TIMEOUT_SECONDS", "28800"),
        ])
        .unwrap_err();
        assert_eq!(error, ConfigError::Missing("EMAIL_SMTP_URL"));

        let mut missing_payload_key = production_overrides();
        missing_payload_key.retain(|(key, _)| *key != "EMAIL_PAYLOAD_ENCRYPTION_KEY");
        missing_payload_key.retain(|(key, _)| *key != "EMAIL_PAYLOAD_ENCRYPTION_KEY_ID");
        assert_eq!(
            parse_api(&missing_payload_key).unwrap_err(),
            ConfigError::Missing("EMAIL_PAYLOAD_ENCRYPTION_KEY_ID")
        );
        missing_payload_key.push(("EMAIL_PAYLOAD_ENCRYPTION_KEY_ID", "prod-key-v1"));
        assert_eq!(
            parse_api(&missing_payload_key).unwrap_err(),
            ConfigError::Missing("EMAIL_PAYLOAD_ENCRYPTION_KEY")
        );

        let mut overrides = production_overrides();
        overrides.push(("LOG_FORMAT", "pretty"));
        let error = parse_api(&overrides).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "LOG_FORMAT",
                ..
            }
        ));

        let config = parse_api(&production_overrides()).expect("valid production configuration");
        assert_eq!(config.runtime.logging.format, LogFormat::Json);
        assert_eq!(
            config.cors_allowed_origins,
            vec!["https://app.omicx.example"]
        );
        assert_eq!(config.public_url, "https://app.omicx.example");
        assert_eq!(config.session_idle_timeout_seconds, 1200);
        assert_eq!(config.session_absolute_timeout_seconds, 28800);
        assert_eq!(config.email.from, "OMICX <no-reply@omicx.example>");
        assert_eq!(config.email_payload_key.key_id, "prod-key-v1");
        assert_eq!(config.channel_credential_key.key_id, "prod-channel-key-v1");
        let debug = format!("{config:?}");
        assert!(!debug.contains("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY="));
        assert!(!debug.contains("prod_whatsapp_app_secret_value"));
        assert!(!debug.contains("prod_whatsapp_verify_token"));

        let mut starttls = production_overrides();
        starttls.retain(|(key, _)| *key != "EMAIL_SMTP_URL");
        starttls.push((
            "EMAIL_SMTP_URL",
            "smtp://user:starttls_secret@smtp.example.test:587?tls=required",
        ));
        let config = parse_api(&starttls).expect("STARTTLS-required SMTP should be accepted");
        assert!(!format!("{config:?}").contains("starttls_secret"));
    }

    #[test]
    fn production_rejects_plaintext_smtp_insecure_public_url_and_invalid_session_order() {
        let mut overrides = production_overrides();
        overrides.retain(|(key, _)| *key != "EMAIL_SMTP_URL");
        overrides.push(("EMAIL_SMTP_URL", "smtp://smtp.example.test:25"));
        let error = parse_api(&overrides).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "EMAIL_SMTP_URL",
                ..
            }
        ));

        let mut overrides = production_overrides();
        overrides.retain(|(key, _)| *key != "APP_PUBLIC_URL");
        overrides.push(("APP_PUBLIC_URL", "http://app.omicx.example"));
        let error = parse_api(&overrides).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "APP_PUBLIC_URL",
                ..
            }
        ));

        let mut overrides = production_overrides();
        overrides.retain(|(key, _)| *key != "SESSION_IDLE_TIMEOUT_SECONDS");
        overrides.push(("SESSION_IDLE_TIMEOUT_SECONDS", "28800"));
        let error = parse_api(&overrides).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "SESSION_IDLE_TIMEOUT_SECONDS",
                ..
            }
        ));
    }

    #[test]
    fn wildcard_or_pathful_cors_origins_are_rejected() {
        for value in [
            "*",
            "https://app.omicx.example/path",
            "https://user:pass@app.omicx.example",
        ] {
            let error = parse_api(&[("CORS_ALLOWED_ORIGINS", value)]).unwrap_err();
            assert!(matches!(
                error,
                ConfigError::Invalid {
                    name: "CORS_ALLOWED_ORIGINS",
                    ..
                }
            ));
        }
    }

    #[test]
    fn invalid_urls_are_rejected_without_echoing_secret_values() {
        let error = parse_api(&[(
            "DATABASE_URL",
            "mysql://omicx:leaked_password@127.0.0.1/omicx",
        )])
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("DATABASE_URL"));
        assert!(!message.contains("leaked_password"));

        let error =
            parse_api(&[("REDIS_URL", "http://:another_password@127.0.0.1:6379")]).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("REDIS_URL"));
        assert!(!message.contains("another_password"));
    }

    #[test]
    fn zero_or_negative_durations_are_rejected() {
        let error = parse_api(&[("REQUEST_TIMEOUT_SECONDS", "0")]).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "REQUEST_TIMEOUT_SECONDS",
                ..
            }
        ));

        let error = parse_api(&[("SHUTDOWN_GRACE_SECONDS", "not-a-number")]).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "SHUTDOWN_GRACE_SECONDS",
                ..
            }
        ));
    }

    #[test]
    fn missing_database_url_is_reported_by_name_only() {
        let map: HashMap<String, String> = HashMap::new();
        let error = DatabaseConfig::from_lookup(&|key| map.get(key).cloned()).unwrap_err();
        assert_eq!(error, ConfigError::Missing("DATABASE_URL"));
    }
}
