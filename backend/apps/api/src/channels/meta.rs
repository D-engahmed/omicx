use std::time::Duration;

use async_trait::async_trait;
use reqwest::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::channels::credentials::WhatsAppCredentials;

const SIGNATURE_PREFIX: &str = "sha256=";
const MAX_PROVIDER_RESPONSE_BYTES: usize = 65_536;
pub const MAX_PRE_ACCEPTANCE_ATTEMPTS: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderOutcome {
    Accepted { provider_message_id: String },
    RetryableFailure { error_code: String },
    DefinitiveFailure { error_code: String },
    Ambiguous { error_code: String },
}

pub struct OutboundProviderRequest<'a> {
    pub message_id: uuid::Uuid,
    pub attempt_id: uuid::Uuid,
    pub phone_number_id: &'a str,
    pub recipient_phone: &'a str,
    pub body: &'a str,
    pub credentials: &'a WhatsAppCredentials,
}

impl std::fmt::Debug for OutboundProviderRequest<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OutboundProviderRequest")
            .field("message_id", &self.message_id)
            .field("attempt_id", &self.attempt_id)
            .field("phone_number_id", &self.phone_number_id)
            .field("recipient_phone", &self.recipient_phone)
            .field("body_length", &self.body.chars().count())
            .field("credentials", &"<redacted>")
            .finish()
    }
}

#[async_trait]
pub trait WhatsAppProvider: Send + Sync {
    async fn send_text(&self, request: &OutboundProviderRequest<'_>) -> ProviderOutcome;
}

/// `X-Hub-Signature-256` verification with constant-time comparison.
pub fn verify_meta_signature(app_secret: &str, header: Option<&str>, raw_body: &[u8]) -> bool {
    let Some(header) = header.map(str::trim) else {
        return false;
    };
    let Some(encoded) = header.strip_prefix(SIGNATURE_PREFIX) else {
        return false;
    };
    if encoded.len() != 64 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    let expected = hmac_sha256_hex(app_secret.as_bytes(), raw_body);
    constant_time_equal(encoded.as_bytes(), expected.as_bytes())
}

pub fn hmac_sha256_hex(secret: &[u8], message: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if secret.len() > BLOCK_SIZE {
        let digest = Sha256::digest(secret);
        key_block[..digest.len()].copy_from_slice(&digest);
    } else {
        key_block[..secret.len()].copy_from_slice(secret);
    }

    let mut inner_pad = [0u8; BLOCK_SIZE];
    let mut outer_pad = [0u8; BLOCK_SIZE];
    for index in 0..BLOCK_SIZE {
        inner_pad[index] = key_block[index] ^ 0x36;
        outer_pad[index] = key_block[index] ^ 0x5c;
    }

    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    let digest = outer.finalize();

    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

pub fn constant_time_equal(first: &[u8], second: &[u8]) -> bool {
    if first.len() != second.len() {
        return false;
    }
    let mut difference = 0u8;
    for (left, right) in first.iter().zip(second.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

pub fn sanitize_provider_error_code(raw: &str) -> String {
    let mut code = String::new();
    for (index, ch) in raw.trim().to_ascii_lowercase().chars().enumerate() {
        let valid = if index == 0 {
            ch.is_ascii_lowercase()
        } else {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'
        };
        if valid && code.len() < 64 {
            code.push(ch);
        } else if !code.is_empty() {
            break;
        }
    }
    if code.len() < 3 || !code.as_bytes()[0].is_ascii_lowercase() {
        "provider_error".to_owned()
    } else {
        code
    }
}

pub fn graph_api_version_valid(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix('v') else {
        return false;
    };
    let Some((major, minor)) = rest.split_once('.') else {
        return false;
    };
    !major.is_empty()
        && major.len() <= 3
        && minor.len() <= 2
        && major.bytes().all(|byte| byte.is_ascii_digit())
        && minor.bytes().all(|byte| byte.is_ascii_digit())
}

pub fn classify_meta_response(status: StatusCode, body: &[u8]) -> ProviderOutcome {
    let parsed: Option<Value> = serde_json::from_slice(body).ok();

    if status.is_success() {
        let provider_message_id = parsed
            .as_ref()
            .and_then(|value| value.get("messages"))
            .and_then(|value| value.as_array())
            .and_then(|messages| messages.first())
            .and_then(|message| message.get("id"))
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| {
                !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
            });
        return match provider_message_id {
            Some(provider_message_id) => ProviderOutcome::Accepted {
                provider_message_id: provider_message_id.to_owned(),
            },
            None => ProviderOutcome::Ambiguous {
                error_code: "provider_response_invalid".to_owned(),
            },
        };
    }

    let meta_error = parsed.as_ref().and_then(|value| value.get("error"));
    let meta_code = meta_error
        .and_then(|error| error.get("code"))
        .and_then(|value| value.as_i64());
    let meta_subcode = meta_error
        .and_then(|error| error.get("error_subcode"))
        .and_then(|value| value.as_i64());
    let error_code = match meta_code {
        Some(code) => sanitize_provider_error_code(&format!("meta_{code}")),
        None => sanitize_provider_error_code(&format!("provider_http_{}", status.as_u16())),
    };

    match status.as_u16() {
        408 => ProviderOutcome::RetryableFailure {
            error_code: "provider_timeout".to_owned(),
        },
        429 => ProviderOutcome::RetryableFailure {
            error_code: "meta_rate_limited".to_owned(),
        },
        400..=499 => ProviderOutcome::DefinitiveFailure { error_code },
        500..=599 => ProviderOutcome::Ambiguous {
            error_code: sanitize_provider_error_code(&format!(
                "provider_unavailable_{}",
                meta_subcode.unwrap_or(i64::from(status.as_u16()))
            )),
        },
        _ => ProviderOutcome::Ambiguous {
            error_code: "provider_unexpected_status".to_owned(),
        },
    }
}

pub struct MetaCloudProvider {
    client: reqwest::Client,
    graph_api_version: String,
}

impl MetaCloudProvider {
    pub fn new(graph_api_version: &str, request_timeout: Duration) -> Result<Self, &'static str> {
        if !graph_api_version_valid(graph_api_version) {
            return Err("WhatsApp Graph API version is invalid");
        }
        let client = reqwest::Client::builder()
            .timeout(request_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "WhatsApp HTTP client initialization failed")?;
        Ok(Self {
            client,
            graph_api_version: graph_api_version.to_owned(),
        })
    }

    pub fn messages_url(&self, phone_number_id: &str) -> String {
        format!(
            "https://graph.facebook.com/{}/{}/messages",
            self.graph_api_version, phone_number_id
        )
    }
}

#[async_trait]
impl WhatsAppProvider for MetaCloudProvider {
    async fn send_text(&self, request: &OutboundProviderRequest<'_>) -> ProviderOutcome {
        let payload = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": request.recipient_phone,
            "type": "text",
            "text": {
                "preview_url": false,
                "body": request.body
            }
        });

        let response = match self
            .client
            .post(self.messages_url(request.phone_number_id))
            .bearer_auth(&request.credentials.access_token)
            .json(&payload)
            .send()
            .await
        {
            Ok(response) => response,
            Err(error) => {
                if error.is_timeout() {
                    return ProviderOutcome::Ambiguous {
                        error_code: "network_timeout".to_owned(),
                    };
                }
                if error.is_connect() {
                    return ProviderOutcome::RetryableFailure {
                        error_code: "network_connect_failed".to_owned(),
                    };
                }
                return ProviderOutcome::Ambiguous {
                    error_code: "network_outcome_unknown".to_owned(),
                };
            }
        };

        let status = response.status();
        if let Some(length) = response.content_length()
            && length > MAX_PROVIDER_RESPONSE_BYTES as u64
        {
            return ProviderOutcome::Ambiguous {
                error_code: "provider_response_too_large".to_owned(),
            };
        }
        let body = match response.bytes().await {
            Ok(body) if body.len() <= MAX_PROVIDER_RESPONSE_BYTES => body,
            _ => {
                return ProviderOutcome::Ambiguous {
                    error_code: "provider_response_unreadable".to_owned(),
                };
            }
        };

        classify_meta_response(status, &body)
    }
}

/// Development/test deterministic provider selected only by explicit worker
/// configuration (`WHATSAPP_PROVIDER_MODE=simulated`).
pub struct SimulatedWhatsAppProvider;

#[async_trait]
impl WhatsAppProvider for SimulatedWhatsAppProvider {
    async fn send_text(&self, request: &OutboundProviderRequest<'_>) -> ProviderOutcome {
        let trimmed = request.body.trim_start();
        if trimmed.starts_with("[sim:reject]") {
            return ProviderOutcome::DefinitiveFailure {
                error_code: "simulated_rejection".to_owned(),
            };
        }
        if trimmed.starts_with("[sim:retry]") {
            return ProviderOutcome::RetryableFailure {
                error_code: "simulated_temporary_error".to_owned(),
            };
        }
        if trimmed.starts_with("[sim:ambiguous]") {
            return ProviderOutcome::Ambiguous {
                error_code: "simulated_ambiguous_outcome".to_owned(),
            };
        }
        ProviderOutcome::Accepted {
            provider_message_id: format!("simulated:{}:{}", request.message_id, request.attempt_id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_verification_matches_known_vector_and_rejects_tampering() {
        // RFC 4231 test case 2.
        let mac = hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            mac,
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let body = b"{\"object\":\"whatsapp_business_account\"}";
        let mac = hmac_sha256_hex(b"dev-secret", body);
        let header = format!("sha256={mac}");
        assert!(verify_meta_signature("dev-secret", Some(&header), body));
        assert!(!verify_meta_signature("wrong", Some(&header), body));
        assert!(!verify_meta_signature("dev-secret", Some(&header), b"{}"));
        assert!(!verify_meta_signature("dev-secret", None, body));
        assert!(!verify_meta_signature(
            "dev-secret",
            Some("sha1=abcd"),
            body
        ));
        assert!(!verify_meta_signature(
            "dev-secret",
            Some(&header.to_uppercase()),
            body
        ));
    }

    #[test]
    fn provider_response_classification_is_conservative() {
        let body = br#"{"messages":[{"id":"wamid.abc"}]}"#;
        assert_eq!(
            classify_meta_response(StatusCode::OK, body),
            ProviderOutcome::Accepted {
                provider_message_id: "wamid.abc".to_owned()
            }
        );
        assert!(matches!(
            classify_meta_response(StatusCode::OK, br#"{"messages":[]}"#),
            ProviderOutcome::Ambiguous { .. }
        ));
        assert_eq!(
            classify_meta_response(StatusCode::BAD_REQUEST, br#"{"error":{"code":131047}}"#),
            ProviderOutcome::DefinitiveFailure {
                error_code: "meta_131047".to_owned()
            }
        );
        assert_eq!(
            classify_meta_response(StatusCode::TOO_MANY_REQUESTS, b"{}"),
            ProviderOutcome::RetryableFailure {
                error_code: "meta_rate_limited".to_owned()
            }
        );
        assert!(matches!(
            classify_meta_response(StatusCode::BAD_GATEWAY, b"{}"),
            ProviderOutcome::Ambiguous { .. }
        ));
        assert!(graph_api_version_valid("v23.0"));
        assert!(!graph_api_version_valid("v23.0/../../evil"));
    }
}
