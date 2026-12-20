use std::fmt;
use std::net::SocketAddr;

use thiserror::Error;
use url::Url;

pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

const DEV_DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
const DEV_DEFAULT_CORS_ORIGINS: &[&str] = &[
    "http://localhost:5173",
    "http://localhost:5174",
    "http://127.0.0.1:5173",
    "http://127.0.0.1:5174",
];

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

fn validate_postgres_url(raw: &str) -> Result<String, ConfigError> {
    let parsed = Url::parse(raw).map_err(|_| {
        invalid(
            "DATABASE_URL",
            "expected a valid postgres:// or postgresql:// URL",
        )
    })?;

    if !matches!(parsed.scheme(), "postgres" | "postgresql") {
        return Err(invalid(
            "DATABASE_URL",
            "expected a postgres:// or postgresql:// URL",
        ));
    }

    if parsed.host_str().is_none() {
        return Err(invalid("DATABASE_URL", "URL must include a host"));
    }

    if parsed.path().trim_matches('/').is_empty() {
        return Err(invalid("DATABASE_URL", "URL must include a database name"));
    }

    Ok(raw.to_owned())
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
        Self::from_lookup(&|key| std::env::var(key).ok())
    }

    pub fn from_lookup(lookup: EnvLookup<'_>) -> Result<Self, ConfigError> {
        let url = validate_postgres_url(&required(lookup, "DATABASE_URL")?)?;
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

        Ok(Self {
            runtime,
            bind_addr,
            cors_allowed_origins,
            request_timeout_seconds,
        })
    }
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

        let debug = format!("{config:?}");
        assert!(!debug.contains("super_secret_db_password"));
        assert!(!debug.contains("super_secret_redis_password"));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn production_requires_explicit_bind_and_cors_and_json_logs() {
        let error = parse_api(&[("APP_ENV", "production")]).unwrap_err();
        assert_eq!(error, ConfigError::Missing("API_BIND_ADDR"));

        let error =
            parse_api(&[("APP_ENV", "production"), ("API_BIND_ADDR", "0.0.0.0:8080")]).unwrap_err();
        assert_eq!(error, ConfigError::Missing("CORS_ALLOWED_ORIGINS"));

        let error = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
            ("LOG_FORMAT", "pretty"),
        ])
        .unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Invalid {
                name: "LOG_FORMAT",
                ..
            }
        ));

        let config = parse_api(&[
            ("APP_ENV", "production"),
            ("API_BIND_ADDR", "0.0.0.0:8080"),
            ("CORS_ALLOWED_ORIGINS", "https://app.omicx.example"),
        ])
        .expect("valid production configuration");
        assert_eq!(config.runtime.logging.format, LogFormat::Json);
        assert_eq!(
            config.cors_allowed_origins,
            vec!["https://app.omicx.example"]
        );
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
