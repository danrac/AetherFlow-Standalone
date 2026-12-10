#[cfg(not(test))]
pub const SPARKLE_ARCHIVE_SHA256: &str =
    "c2bf58aa8387266ac179357b1415d6f2635f044da8be41042af32425dae6da0c";

pub fn valid_feed_url(feed: &str) -> bool {
    if !feed.is_ascii()
        || feed
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
        || feed.contains(['\\', '#'])
    {
        return false;
    }
    let Some(authority) = feed.strip_prefix("https://") else {
        return false;
    };
    let authority = authority.split(['/', '?']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((host, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let port = if suffix.is_empty() {
            None
        } else {
            suffix.strip_prefix(':')
        };
        if !suffix.is_empty() && port.is_none() {
            return false;
        }
        (host, port)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            Some(_) => return false,
            None => (authority, None),
        };
        (host, port)
    };
    let valid_dns = !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.as_bytes()[0].is_ascii_alphanumeric()
                && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    let valid_ipv6 = host.contains(':') && host.parse::<std::net::Ipv6Addr>().is_ok();
    if !valid_dns && !valid_ipv6 {
        return false;
    }
    if let Some(port) = port {
        if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        if port.parse::<u16>().ok().filter(|port| *port > 0).is_none() {
            return false;
        }
    }
    true
}

pub fn valid_ed25519_public_key(encoded: &str) -> bool {
    if !encoded.is_ascii()
        || encoded.len() != 44
        || !encoded.ends_with('=')
        || encoded.as_bytes()[..43].contains(&b'=')
    {
        return false;
    }
    let mut accumulator = 0u32;
    let mut bits = 0u8;
    let mut decoded = Vec::with_capacity(32);
    for byte in encoded.bytes().take(43) {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return false,
        };
        accumulator = (accumulator << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            decoded.push(((accumulator >> bits) & 0xff) as u8);
        }
    }
    decoded.len() == 32 && bits == 2 && accumulator & 0x3 == 0
}

#[cfg(test)]
mod tests {
    use super::{valid_ed25519_public_key, valid_feed_url};

    #[test]
    fn accepts_only_credential_free_https_feed_urls_with_hosts() {
        assert!(valid_feed_url("https://updates.example.test/appcast.xml"));
        assert!(valid_feed_url("https://[2001:db8::1]:8443/feed"));
        for invalid in [
            "http://updates.example.test/feed",
            "https:///feed",
            "https://user@updates.example.test/feed",
            "https://updates.example.test/feed#fragment",
            "https://updates.example.test/has space",
            "https://:8443/feed",
            "https://updates.example.test:",
            "https://updates.example.test:abc/feed",
            "https://updates.example.test:65536/feed",
            "https://updates.example.test\\@evil.test/feed",
            "https://[:::]/feed",
            "https://-bad-label.example/feed",
        ] {
            assert!(!valid_feed_url(invalid), "accepted {invalid}");
        }
    }

    #[test]
    fn accepts_only_canonical_base64_for_32_bytes() {
        assert!(valid_ed25519_public_key(
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
        ));
        assert!(!valid_ed25519_public_key("not-a-key"));
        assert!(!valid_ed25519_public_key(&format!("{}é", "A".repeat(42))));
        assert!(!valid_ed25519_public_key(
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAB="
        ));
    }
}
