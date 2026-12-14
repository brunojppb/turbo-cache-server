/// One cached artifact, scoped to a storage namespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactId {
    pub team: String,
    pub hash: String,
}

/// Longest accepted team, in bytes.
pub const MAX_TEAM_LEN: usize = 255;
/// Longest accepted hash, in bytes.
pub const MAX_HASH_LEN: usize = 128;

impl ArtifactId {
    /// Builds an id when both values are single object-key segments.
    pub fn new(team: String, hash: String) -> Option<Self> {
        (is_key_segment(&team, MAX_TEAM_LEN) && is_key_segment(&hash, MAX_HASH_LEN))
            .then_some(Self { team, hash })
    }
}

/// A non-empty value of ASCII letters, digits, `-`, `_` and `.`, up to `max_len` bytes.
/// The alphabet keeps the value one URL path segment and safe in S3 user metadata.
/// URL parsing resolves `.` and `..`, so these could move an object key into
/// another namespace. The length cap keeps the full key under the S3 limit of 1024 bytes.
fn is_key_segment(value: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&value.len())
        && !matches!(value, "." | "..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The two optional values Turborepo associates with artifact bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtifactMetadata {
    pub tag: Option<String>,
    pub duration: Option<u64>,
}

impl ArtifactMetadata {
    pub fn parse_duration(raw: &str) -> Option<u64> {
        raw.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(team: &str, hash: &str) -> Option<ArtifactId> {
        ArtifactId::new(team.to_owned(), hash.to_owned())
    }

    #[test]
    fn accepts_plain_team_and_hash() {
        assert!(id("my-team", "abc123").is_some());
        assert!(id("team_x.y", "a..b").is_some());
        assert!(id("...", "abc123").is_some());
    }

    #[test]
    fn accepts_real_turborepo_ids() {
        assert!(id("my-team", "0123456789abcdef").is_some());
        assert!(id("team_abc123", "ABCDEF0123").is_some());
        assert!(id("mock-team", "mock-file-hash").is_some());
    }

    #[test]
    fn rejects_characters_outside_the_key_alphabet() {
        for bad in [" ", "\0", "\n", "%", "?", "#", "+", "é", "a:b"] {
            assert_eq!(id(bad, "abc"), None, "team {bad:?}");
            assert_eq!(id("team", bad), None, "hash {bad:?}");
        }
    }

    #[test]
    fn bounds_team_and_hash_length() {
        assert!(id(&"a".repeat(MAX_TEAM_LEN), "abc").is_some());
        assert!(id(&"a".repeat(MAX_TEAM_LEN + 1), "abc").is_none());
        assert!(id("team", &"a".repeat(MAX_HASH_LEN)).is_some());
        assert!(id("team", &"a".repeat(MAX_HASH_LEN + 1)).is_none());
    }

    #[test]
    fn rejects_values_that_change_the_object_path() {
        for bad in ["", ".", "..", "a/b", "../other", "a\\b", "..\\other"] {
            assert_eq!(id(bad, "abc123"), None, "team {bad:?}");
            assert_eq!(id("my-team", bad), None, "hash {bad:?}");
        }
    }
}
