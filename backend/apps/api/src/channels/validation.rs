use url::Url;

use crate::crypto::{generate_opaque_token, sha256_base64};

pub const MAX_WIDGET_ORIGINS: usize = 10;
pub const CONTRAST_MIN_RATIO: f64 = 4.5;

pub fn validate_display_name(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.chars().count() < 2
        || value.chars().count() > 120
        || value.chars().any(|ch| ch.is_control())
    {
        return Err("Channel display name must be between 2 and 120 characters");
    }
    Ok(value.to_owned())
}

pub fn validate_widget_display_name(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.chars().count() < 2
        || value.chars().count() > 80
        || value.chars().any(|ch| ch.is_control())
    {
        return Err("Widget display name must be between 2 and 80 characters");
    }
    Ok(value.to_owned())
}

pub fn validate_welcome_message(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.is_empty()
        || value.chars().count() > 500
        || value
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err("Welcome message must be between 1 and 500 characters");
    }
    Ok(value.to_owned())
}

pub fn normalize_primary_color(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim().to_ascii_uppercase();
    if value.len() != 7
        || !value.starts_with('#')
        || !value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("Primary color must be a six-digit hex color such as #0B3D2E");
    }
    if !has_white_text_contrast(&value) {
        return Err("Primary color must meet WCAG AA 4.5:1 contrast with white button text");
    }
    Ok(value)
}

pub fn relative_luminance(hex_color: &str) -> f64 {
    let bytes = hex_color.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return 0.0;
    }
    let channel = |slice: &str| -> f64 {
        let value = u8::from_str_radix(slice, 16).unwrap_or(0) as f64 / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = channel(&hex_color[1..3]);
    let g = channel(&hex_color[3..5]);
    let b = channel(&hex_color[5..7]);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast_ratio(first: &str, second: &str) -> f64 {
    let first_luminance = relative_luminance(first);
    let second_luminance = relative_luminance(second);
    let lighter = first_luminance.max(second_luminance);
    let darker = first_luminance.min(second_luminance);
    (lighter + 0.05) / (darker + 0.05)
}

pub fn has_white_text_contrast(hex_color: &str) -> bool {
    contrast_ratio(hex_color, "#FFFFFF") >= CONTRAST_MIN_RATIO
}

pub fn validate_logo_url(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(candidate) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if candidate.len() > 500
        || candidate
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("Logo URL must be a valid HTTPS URL up to 500 characters");
    }
    let parsed = Url::parse(candidate).map_err(|_| "Logo URL must be a valid HTTPS URL")?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.fragment().is_some()
    {
        return Err("Logo URL must be an absolute HTTPS URL without embedded credentials");
    }
    Ok(Some(candidate.to_owned()))
}

pub fn normalize_origin(raw: &str) -> Result<String, &'static str> {
    let candidate = raw.trim();
    if candidate.is_empty() || candidate.len() > 255 || candidate.contains('*') {
        return Err("Allowed origins must be explicit HTTPS origins without wildcards");
    }
    if candidate
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("Allowed origins must be explicit HTTPS origins without whitespace");
    }
    let parsed =
        Url::parse(candidate).map_err(|_| "Allowed origins must be valid HTTPS origins")?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("Allowed origins must contain only scheme, host, and optional port");
    }
    let origin = parsed.origin().ascii_serialization();
    if origin == "null" || !origin.starts_with("https://") || origin.len() > 255 {
        return Err("Allowed origins must be explicit HTTPS origins");
    }
    Ok(origin)
}

pub fn validate_allowed_origins(raw: &[String]) -> Result<Vec<String>, &'static str> {
    if raw.is_empty() {
        return Err("At least one allowed HTTPS origin is required");
    }
    if raw.len() > MAX_WIDGET_ORIGINS {
        return Err("At most 10 allowed HTTPS origins are permitted");
    }
    let mut normalized = Vec::with_capacity(raw.len());
    for item in raw {
        let origin = normalize_origin(item)?;
        if normalized.contains(&origin) {
            return Err("Allowed origins must not contain duplicates");
        }
        normalized.push(origin);
    }
    Ok(normalized)
}

pub fn normalize_test_phone(raw: &str) -> Result<String, &'static str> {
    let normalized = normalize_phone_digits(raw, 8, 15)?;
    Ok(normalized)
}

pub fn normalize_sender_phone(raw: &str) -> Result<String, &'static str> {
    normalize_phone_digits(raw, 5, 20)
}

fn normalize_phone_digits(raw: &str, min: usize, max: usize) -> Result<String, &'static str> {
    let mut digits = String::new();
    for (index, ch) in raw.trim().chars().enumerate() {
        if ch == '+' && index == 0 {
            continue;
        }
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if matches!(ch, ' ' | '-' | '(' | ')' | '.') {
            continue;
        } else {
            return Err("Phone number contains unsupported characters");
        }
    }
    if digits.len() < min || digits.len() > max {
        return Err("Phone number must contain a valid country code and subscriber number");
    }
    Ok(digits)
}

pub fn generate_activation_code() -> String {
    use rand_core::{OsRng, RngCore};
    let mut bytes = [0u8; 4];
    OsRng.fill_bytes(&mut bytes);
    format!("{:08}", u32::from_be_bytes(bytes) % 100_000_000)
}

pub fn hash_activation_code(code: &str) -> String {
    sha256_base64(code)
}

pub fn issue_visitor_token() -> (String, String) {
    let token = generate_opaque_token();
    let hash = sha256_base64(&token);
    (token, hash)
}

pub fn hash_visitor_token(token: &str) -> String {
    sha256_base64(token)
}

pub fn is_valid_visitor_token_shape(token: &str) -> bool {
    token.len() == 43
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn validate_reason_code(raw: &str) -> Result<String, &'static str> {
    let value = raw.trim();
    if value.is_empty()
        || value.len() > 64
        || !value.as_bytes()[0].is_ascii_lowercase()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return Err("Reason code is invalid");
    }
    Ok(value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_rejects_light_colors_and_accepts_dark_primary() {
        assert!(normalize_primary_color("#0B3D2E").is_ok());
        assert!(normalize_primary_color("#7A7A7A").is_err());
        assert!(normalize_primary_color("#0b3d2e").unwrap() == "#0B3D2E");
        assert!(contrast_ratio("#000000", "#FFFFFF") > 20.0);
    }

    #[test]
    fn origins_require_https_no_wildcards_or_paths_and_are_deduplicated() {
        assert_eq!(
            normalize_origin(" HTTPS://Example.COM:443/ ").unwrap(),
            "https://example.com"
        );
        assert_eq!(
            normalize_origin("https://example.com:8443").unwrap(),
            "https://example.com:8443"
        );
        for invalid in [
            "http://example.com",
            "https://*.example.com",
            "https://example.com/path",
            "https://user:pass@example.com",
            "https://example.com?x=1",
        ] {
            assert!(
                normalize_origin(invalid).is_err(),
                "expected rejection: {invalid}"
            );
        }
        assert!(validate_allowed_origins(&["https://example.com".into()]).is_ok());
        assert!(
            validate_allowed_origins(&[
                "https://example.com".into(),
                "https://EXAMPLE.com:443".into()
            ])
            .is_err()
        );
        assert!(validate_allowed_origins(&[]).is_err());
        assert!(
            validate_allowed_origins(
                &(0..11)
                    .map(|i| format!("https://site{i}.example"))
                    .collect::<Vec<_>>()
            )
            .is_err()
        );
    }

    #[test]
    fn phone_and_logo_validation_are_strict() {
        assert_eq!(
            normalize_test_phone("+20 (100) 123-4567").unwrap(),
            "201001234567"
        );
        assert!(normalize_test_phone("123").is_err());
        assert!(
            validate_logo_url(Some("https://cdn.example.com/logo.png"))
                .unwrap()
                .is_some()
        );
        assert!(validate_logo_url(Some("http://cdn.example.com/logo.png")).is_err());
        assert!(validate_logo_url(Some("https://user:pass@cdn.example.com/logo.png")).is_err());
        assert!(validate_logo_url(None).unwrap().is_none());
    }

    #[test]
    fn activation_and_visitor_tokens_are_high_entropy_and_hashed() {
        let code = generate_activation_code();
        assert_eq!(code.len(), 8);
        assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
        assert_eq!(hash_activation_code(&code).len(), 43);
        let (token, hash) = issue_visitor_token();
        assert!(is_valid_visitor_token_shape(&token));
        assert_ne!(token, hash);
        assert_eq!(hash_visitor_token(&token), hash);
    }
}
