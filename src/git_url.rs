//! Handling of Git URLs at transport and presentation boundaries.

/// Git's HTTP credential helpers receive a URL without embedded user information.
/// SSH's user name is part of the transport and must be preserved.
pub(crate) fn for_transport(value: &str) -> String {
    let Some((scheme, rest)) = value.split_once("://") else {
        return value.to_owned();
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return value.to_owned();
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{}", &rest[end..])
}

/// Return the repository name used by profile selectors, excluding URL credentials
/// and query parameters.
pub(crate) fn source_selector(source: &str) -> &str {
    let source = source.split(['?', '#']).next().unwrap_or_default();
    let path = if source.starts_with("git@") {
        source.split_once(':').map_or(source, |(_, path)| path)
    } else {
        source
    };
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".git")
}

/// Hide URL user information, paths, queries and fragments. Credentials can
/// occur in any of those locations, including in otherwise valid URL paths.
pub fn redact(value: &str) -> String {
    let mut result = String::new();
    let mut remaining = value;
    while let Some(separator) = remaining.find("://") {
        let scheme_start = remaining[..separator]
            .char_indices()
            .rev()
            .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')))
            .map_or(0, |(index, ch)| index + ch.len_utf8());
        let scheme = &remaining[scheme_start..separator];
        result.push_str(&remaining[..scheme_start]);
        let tail = &remaining[separator + 3..];
        let token_end = tail
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '<' | '>' | '`'))
            .unwrap_or(tail.len());
        // Malformed URLs can contain unescaped spaces or quotes in user information.
        // If an authority separator occurs later on the same line, hide the line.
        let rest_of_line = tail[token_end..].split('\n').next().unwrap_or_default();
        if rest_of_line.find('@').is_some_and(|at| {
            rest_of_line
                .find("://")
                .is_none_or(|next_scheme| at < next_scheme)
        }) {
            result.push_str("[redacted URL]");
            remaining = &tail[token_end + rest_of_line.len()..];
            continue;
        }
        let token = &tail[..token_end];
        let authority = token.split(['/', '?', '#']).next().unwrap_or_default();
        if token[authority.len()..].contains('@') {
            result.push_str("[redacted URL]");
            remaining = &tail[token_end..];
            continue;
        }
        let host = authority.rsplit('@').next().unwrap_or_default();
        if !scheme.is_empty() && valid_authority(host) {
            result.push_str(scheme);
            result.push_str("://");
            result.push_str(host);
            if token.len() > authority.len() {
                result.push_str("/…");
            }
        } else {
            result.push_str("[redacted URL]");
        }
        remaining = &tail[token_end..];
    }
    result.push_str(remaining);

    // SCP-style Git remotes have no scheme. Remove the entire token so that
    // user names and any path credentials cannot reach output.
    let mut safe = String::new();
    for token in result.split_inclusive(char::is_whitespace) {
        let body = token.trim_end_matches(char::is_whitespace);
        let suffix = &token[body.len()..];
        let scp = body
            .split_once('@')
            .is_some_and(|(_, rest)| rest.contains(':'));
        if scp || body.contains("git@") {
            safe.push_str("[redacted SSH remote]");
        } else {
            safe.push_str(body);
        }
        safe.push_str(suffix);
    }
    safe
}

fn valid_authority(authority: &str) -> bool {
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((address, port)) = rest.split_once(']') else {
            return false;
        };
        return address.parse::<std::net::Ipv6Addr>().is_ok() && valid_port(port);
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        && port.is_none_or(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_port(port: &str) -> bool {
    port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_credentials_and_all_url_components_that_can_contain_secrets() {
        for url in [
            "https://alice:secret@example.com/org/repo.git?token=hidden",
            "http://secret@example.com/secret#ref",
            "https://alice%40example:secret@example.com/org/repo",
        ] {
            assert!(redact(&format!("Clone '{url}' failed")).contains("example.com/…"));
            for secret in ["alice", "secret", "hidden"] {
                assert!(!redact(&format!("Clone '{url}' failed")).contains(secret));
            }
        }
        assert_eq!(redact("git@host:secret/repo"), "[redacted SSH remote]");
        assert_eq!(redact("https://user:password"), "[redacted URL]");
        assert_eq!(
            redact("Invalid https://alice:my password@host/repo"),
            "Invalid [redacted URL]"
        );
        assert_eq!(
            redact("https://alice:123#password@host/repo"),
            "[redacted URL]"
        );
        assert_eq!(redact("https://[::1]:8443/repo"), "https://[::1]:8443/…");
        assert_eq!(redact("plain text"), "plain text");
    }

    #[test]
    fn http_transport_uses_helpers_without_embedded_user_information() {
        assert_eq!(
            for_transport("https://alice:secret@example.com/repo.git"),
            "https://example.com/repo.git"
        );
        assert_eq!(
            for_transport("http://intranet/repo"),
            "http://intranet/repo"
        );
        assert_eq!(for_transport("git@host:org/repo"), "git@host:org/repo");
        assert_eq!(
            source_selector("https://alice:secret@host/team/repo.git?token=hidden"),
            "repo"
        );
        assert_eq!(source_selector("git@host:repo.git"), "repo");
    }
}
