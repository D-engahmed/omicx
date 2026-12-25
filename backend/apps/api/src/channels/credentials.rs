use std::fmt;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use omicx_runtime::config::ChannelCredentialKeyConfig;
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ChannelCredentialError {
    #[error("channel credential encryption failed")]
    EncryptionFailed,
    #[error("channel credential ciphertext is invalid")]
    InvalidCiphertext,
    #[error("channel credential key version is unavailable")]
    KeyMismatch,
    #[error("channel credential payload is invalid")]
    InvalidPayload,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhatsAppCredentials {
    pub access_token: String,
}

impl fmt::Debug for WhatsAppCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WhatsAppCredentials")
            .field("access_token", &"<redacted>")
            .finish()
    }
}

#[derive(Clone)]
pub struct ChannelCredentialCipher {
    key_id: String,
    key: [u8; 32],
}

impl fmt::Debug for ChannelCredentialCipher {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ChannelCredentialCipher")
            .field("key_id", &self.key_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl ChannelCredentialCipher {
    pub fn from_config(config: &ChannelCredentialKeyConfig) -> Self {
        Self {
            key_id: config.key_id.clone(),
            key: config.key,
        }
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    fn aad(&self, channel_connection_id: Uuid) -> Vec<u8> {
        format!(
            "omicx-channel-credentials-v1|{}|whatsapp|{channel_connection_id}",
            self.key_id
        )
        .into_bytes()
    }

    fn cipher(&self) -> Result<Aes256Gcm, ChannelCredentialError> {
        Aes256Gcm::new_from_slice(&self.key).map_err(|_| ChannelCredentialError::EncryptionFailed)
    }

    pub fn encrypt(
        &self,
        channel_connection_id: Uuid,
        credentials: &WhatsAppCredentials,
    ) -> Result<(Vec<u8>, Vec<u8>), ChannelCredentialError> {
        validate_credentials(credentials)?;
        let plaintext = serde_json::to_vec(credentials)
            .map_err(|_| ChannelCredentialError::EncryptionFailed)?;
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let ciphertext = self
            .cipher()?
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plaintext,
                    aad: &self.aad(channel_connection_id),
                },
            )
            .map_err(|_| ChannelCredentialError::EncryptionFailed)?;
        Ok((ciphertext, nonce.to_vec()))
    }

    pub fn decrypt(
        &self,
        key_id: &str,
        channel_connection_id: Uuid,
        ciphertext: &[u8],
        nonce: &[u8],
    ) -> Result<WhatsAppCredentials, ChannelCredentialError> {
        if key_id != self.key_id {
            return Err(ChannelCredentialError::KeyMismatch);
        }
        if nonce.len() != 12 || ciphertext.len() < 16 {
            return Err(ChannelCredentialError::InvalidCiphertext);
        }
        let plaintext = self
            .cipher()?
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &self.aad(channel_connection_id),
                },
            )
            .map_err(|_| ChannelCredentialError::InvalidCiphertext)?;
        let credentials: WhatsAppCredentials = serde_json::from_slice(&plaintext)
            .map_err(|_| ChannelCredentialError::InvalidPayload)?;
        validate_credentials(&credentials)?;
        Ok(credentials)
    }
}

fn validate_credentials(credentials: &WhatsAppCredentials) -> Result<(), ChannelCredentialError> {
    if credentials.access_token.is_empty()
        || credentials.access_token.len() > 2048
        || credentials
            .access_token
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(ChannelCredentialError::InvalidPayload);
    }
    Ok(())
}

pub fn validate_access_token(raw: &str) -> Result<WhatsAppCredentials, &'static str> {
    let token = raw.trim();
    if token.is_empty() || token.len() > 2048 {
        return Err("WhatsApp access token is required");
    }
    if token
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("WhatsApp access token contains invalid characters");
    }
    Ok(WhatsAppCredentials {
        access_token: token.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use omicx_runtime::config::Environment;

    fn cipher() -> ChannelCredentialCipher {
        let config = ChannelCredentialKeyConfig::from_lookup(Environment::Development, &|_| None)
            .expect("dev key config");
        ChannelCredentialCipher::from_config(&config)
    }

    #[test]
    fn credentials_encrypt_with_channel_bound_aad_and_redact_debug() {
        let channel_id = Uuid::new_v4();
        let credentials = validate_access_token("EAAB-example-token").unwrap();
        let (ciphertext, nonce) = cipher().encrypt(channel_id, &credentials).unwrap();
        assert_ne!(ciphertext, b"EAAB-example-token");
        let decrypted = cipher()
            .decrypt(cipher().key_id(), channel_id, &ciphertext, &nonce)
            .unwrap();
        assert_eq!(decrypted.access_token, "EAAB-example-token");
        assert!(
            cipher()
                .decrypt(cipher().key_id(), Uuid::new_v4(), &ciphertext, &nonce)
                .is_err()
        );
        assert!(!format!("{credentials:?}").contains("EAAB-example-token"));
        assert!(!format!("{:?}", cipher()).contains("EAAB"));
    }
}
