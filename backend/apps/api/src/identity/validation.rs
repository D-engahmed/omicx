/// Email normalization policy:
/// - trim surrounding ASCII whitespace;
/// - lowercase ASCII letters only;
/// - do not remove dots, plus suffixes, or any other local-part characters;
/// - ASCII addresses only, one `@`, a valid dotted domain, maximum 254 bytes.
pub fn normalize_email(raw: &str) -> Result<(String, String), &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 254 || !trimmed.is_ascii() {
        return Err("Enter a valid email address");
    }

    if trimmed
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err("Enter a valid email address");
    }

    let mut parts = trimmed.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return Err("Enter a valid email address");
    }
    if local.len() > 64 || domain.len() > 253 {
        return Err("Enter a valid email address");
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return Err("Enter a valid email address");
    }
    if !local.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'.' | b'!'
                    | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'/'
                    | b'='
                    | b'?'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
                    | b'~'
                    | b'-'
            )
    }) {
        return Err("Enter a valid email address");
    }

    let labels = domain.split('.').collect::<Vec<_>>();
    if labels.len() < 2 {
        return Err("Enter a valid email address");
    }
    for label in &labels {
        if label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-') {
            return Err("Enter a valid email address");
        }
        if !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("Enter a valid email address");
        }
    }
    let tld = labels.last().copied().unwrap_or_default();
    if tld.len() < 2 || !tld.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Enter a valid email address");
    }

    Ok((trimmed.to_owned(), trimmed.to_ascii_lowercase()))
}

/// Password policy for V1.0: 12–128 characters, at least one letter and one
/// digit, no control characters. Passwords are never trimmed or logged.
pub fn validate_password(password: &str) -> Result<(), &'static str> {
    let length = password.chars().count();
    if !(12..=128).contains(&length) {
        return Err("Password must be between 12 and 128 characters");
    }
    if password.chars().any(|character| character.is_control()) {
        return Err("Password must not contain control characters");
    }
    if !password.chars().any(|character| character.is_alphabetic())
        || !password.chars().any(|character| character.is_numeric())
    {
        return Err("Password must include at least one letter and one number");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_normalization_trims_and_lowercases_without_provider_rewrites() {
        let (email, normalized) = normalize_email("  User.Name+Tag@Example.COM ").unwrap();
        assert_eq!(email, "User.Name+Tag@Example.COM");
        assert_eq!(normalized, "user.name+tag@example.com");
    }

    #[test]
    fn invalid_emails_are_rejected() {
        for value in [
            "",
            "no-at",
            "a@b",
            "a..b@example.com",
            "a@-example.com",
            "a@example.c",
        ] {
            assert!(
                normalize_email(value).is_err(),
                "expected rejection for {value:?}"
            );
        }
    }

    #[test]
    fn password_policy_enforces_length_and_character_classes() {
        assert!(validate_password("short1").is_err());
        assert!(validate_password("allletterspassword").is_err());
        assert!(validate_password("1234567890123").is_err());
        assert!(validate_password("Valid Password 42").is_ok());
    }
}
