use std::cmp::Ordering;

#[derive(PartialEq, Eq)]
struct Version<'a> {
    core: [u64; 3],
    prerelease: Option<&'a str>,
}

impl<'a> Version<'a> {
    fn parse(value: &'a str) -> Option<Self> {
        let (version, build) = split_optional(value, '+');
        if build.is_some_and(|build| !valid_identifiers(build, false)) {
            return None;
        }
        let (core, prerelease) = split_optional(version, '-');
        if prerelease.is_some_and(|pre| !valid_identifiers(pre, true)) {
            return None;
        }
        let mut parts = core.split('.');
        let mut numbers = [0; 3];
        for number in &mut numbers {
            let part = parts.next()?;
            if !numeric(part) || (part.starts_with('0') && part.len() > 1) {
                return None;
            }
            *number = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Self {
            core: numbers,
            prerelease,
        })
    }
}

fn split_optional(value: &str, separator: char) -> (&str, Option<&str>) {
    match value.split_once(separator) {
        Some((base, suffix)) => (base, Some(suffix)),
        None => (value, None),
    }
}

fn numeric(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_identifiers(value: &str, prerelease: bool) -> bool {
    value.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !(prerelease && numeric(part) && part.starts_with('0') && part.len() > 1)
    })
}

fn prerelease_cmp(actual: &str, lower: &str) -> Ordering {
    let order = |value: &str| {
        if numeric(value) {
            (0, value.len())
        } else {
            (1, 0)
        }
    };
    for (a, b) in actual.split('.').zip(lower.split('.')) {
        let result = order(a).cmp(&order(b)).then_with(|| a.cmp(b));
        if result != Ordering::Equal {
            return result;
        }
    }
    actual.split('.').count().cmp(&lower.split('.').count())
}

pub(crate) fn valid_constraint(requested: &str) -> bool {
    Version::parse(requested.strip_prefix('^').unwrap_or(requested)).is_some()
}

pub(crate) fn version_matches(requested: &str, actual: &str) -> bool {
    let Some(actual) = Version::parse(actual) else {
        return false;
    };
    let Some(caret) = requested.strip_prefix('^') else {
        return Version::parse(requested) == Some(actual);
    };
    let Some(lower) = Version::parse(caret) else {
        return false;
    };
    let upper_prefix = match lower.core {
        [0, 0, _] => 3,
        [0, _, _] => 2,
        _ => 1,
    };
    if actual.core < lower.core || actual.core[..upper_prefix] != lower.core[..upper_prefix] {
        return false;
    }
    match (actual.prerelease, lower.prerelease) {
        (None, _) => true,
        (Some(actual_pre), Some(lower_pre)) if actual.core == lower.core => {
            prerelease_cmp(actual_pre, lower_pre) != Ordering::Less
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_caret_constraints_follow_semver_precedence() {
        assert!(version_matches("1.2.3", "1.2.3+build"));
        assert!(version_matches("^1.2.3-beta.2", "1.2.3-beta.10"));
        assert!(version_matches("^1.2.3-beta.2", "1.2.3"));
        assert!(!version_matches("^1.2.3-beta.2", "1.2.4-beta.2"));
        assert!(!version_matches("^0.1.3", "0.2.0"));
        assert!(!version_matches("^0.0.3", "0.0.4"));
        assert!(!valid_constraint(">=1.2.3"));
        assert!(!valid_constraint("1.02.3"));
        assert!(!valid_constraint("1.2.3-beta.02"));
    }
}
