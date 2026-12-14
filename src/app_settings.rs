use secrecy::SecretString;
use std::env;
use std::fmt;
use std::str::FromStr;

/// Server-side encryption algorithms supported by AWS S3.
/// See: https://docs.aws.amazon.com/AmazonS3/latest/API/API_PutObject.html
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3ServerSideEncryption {
    Aes256,
    AwsFsx,
    AwsKms,
    AwsKmsDsse,
}

impl S3ServerSideEncryption {
    /// Returns the string value expected by the S3 API
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Aes256 => "AES256",
            Self::AwsFsx => "aws:fsx",
            Self::AwsKms => "aws:kms",
            Self::AwsKmsDsse => "aws:kms:dsse",
        }
    }
}

impl AsRef<str> for S3ServerSideEncryption {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for S3ServerSideEncryption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for S3ServerSideEncryption {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "AES256" => Ok(Self::Aes256),
            "aws:fsx" => Ok(Self::AwsFsx),
            "aws:kms" => Ok(Self::AwsKms),
            "aws:kms:dsse" => Ok(Self::AwsKmsDsse),
            _ => Err(format!(
                "Invalid S3 server-side encryption value: '{}'. \
                 Valid values are: AES256, aws:fsx, aws:kms, aws:kms:dsse",
                s
            )),
        }
    }
}

#[derive(Clone)]
pub struct AppSettings {
    /// Host where to bind the server to
    /// Defaults to the loopback address
    pub host: String,
    pub port: u16,
    pub s3_access_key: Option<SecretString>,
    pub s3_secret_key: Option<SecretString>,
    pub s3_endpoint: Option<String>,
    /// if your S3-compatible store does not support requests
    /// like https://bucket.hostname.domain/. Setting `s3_use_path_style`
    /// to true configures the S3 client to make requests like
    /// https://hostname.domain/bucket instead.
    pub s3_use_path_style: bool,
    pub s3_region: String,
    pub s3_bucket_name: String,
    /// The server-side encryption algorithm to use for the S3 bucket.
    pub s3_server_side_encryption: Option<S3ServerSideEncryption>,
    pub turbo_token: Option<SecretString>,
}

/// A setting the server cannot start with. Never holds a raw env value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    Invalid {
        name: &'static str,
        expected: &'static str,
    },
    HalfSetS3Keys,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid { name, expected } => {
                write!(f, "{name} is not valid. Expected {expected}.")
            }
            Self::HalfSetS3Keys => write!(
                f,
                "Only one of S3_ACCESS_KEY and S3_SECRET_KEY is set. \
                 Set both, or neither to use the default AWS credentials."
            ),
        }
    }
}

impl std::error::Error for SettingsError {}

/// Reads one setting. Empty and whitespace-only values count as unset.
fn read(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name).filter(|v| !v.trim().is_empty())
}

/// Parses a boolean setting. Accepts true, false, 1, 0, yes, no in any case.
fn parse_bool(name: &'static str, raw: &str) -> Result<bool, SettingsError> {
    let is_any = |words: &[&str]| words.iter().any(|w| raw.trim().eq_ignore_ascii_case(w));
    if is_any(&["true", "1", "yes"]) {
        Ok(true)
    } else if is_any(&["false", "0", "no"]) {
        Ok(false)
    } else {
        Err(SettingsError::Invalid {
            name,
            expected: "one of true, false, 1, 0, yes, no (any case)",
        })
    }
}

/// Builds the settings from a lookup function for env values.
pub fn settings_from(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<AppSettings, SettingsError> {
    let port = match read(&lookup, "PORT") {
        None => 8000,
        Some(v) => v.parse::<u16>().map_err(|_| SettingsError::Invalid {
            name: "PORT",
            expected: "a port number from 0 to 65535",
        })?,
    };

    let s3_server_side_encryption = read(&lookup, "S3_SERVER_SIDE_ENCRYPTION")
        .map(|v| {
            v.parse::<S3ServerSideEncryption>()
                .map_err(|_| SettingsError::Invalid {
                    name: "S3_SERVER_SIDE_ENCRYPTION",
                    expected: "one of AES256, aws:fsx, aws:kms, aws:kms:dsse",
                })
        })
        .transpose()?;

    let secret = |name| read(&lookup, name).map(SecretString::from);
    let s3_access_key = secret("S3_ACCESS_KEY");
    let s3_secret_key = secret("S3_SECRET_KEY");
    if s3_access_key.is_some() != s3_secret_key.is_some() {
        return Err(SettingsError::HalfSetS3Keys);
    }

    let s3_use_path_style = match read(&lookup, "S3_USE_PATH_STYLE") {
        None => false,
        Some(v) => parse_bool("S3_USE_PATH_STYLE", &v)?,
    };

    Ok(AppSettings {
        host: read(&lookup, "HOST").unwrap_or_else(|| "127.0.0.1".to_owned()),
        port,
        s3_access_key,
        s3_secret_key,
        s3_region: read(&lookup, "S3_REGION").unwrap_or_else(|| "eu-central-1".to_owned()),
        s3_endpoint: read(&lookup, "S3_ENDPOINT"),
        // Artifacts are scoped by the "TURBO_TEAM" name sent by Turborepo,
        // which becomes a folder inside this bucket.
        s3_bucket_name: read(&lookup, "S3_BUCKET_NAME").unwrap_or_else(|| "turbo".to_owned()),
        s3_use_path_style,
        s3_server_side_encryption,
        turbo_token: secret("TURBO_TOKEN"),
    })
}

/// Reads the settings from the process environment.
pub fn get_settings() -> Result<AppSettings, SettingsError> {
    settings_from(|name| env::var(name).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::ExposeSecret;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    fn assert_defaults(s: &AppSettings) {
        assert_eq!(s.port, 8000);
        assert_eq!(s.host, "127.0.0.1");
        assert_eq!(s.s3_region, "eu-central-1");
        assert_eq!(s.s3_bucket_name, "turbo");
        assert!(!s.s3_use_path_style);
        assert!(s.s3_access_key.is_none());
        assert!(s.s3_secret_key.is_none());
        assert!(s.s3_endpoint.is_none());
        assert!(s.s3_server_side_encryption.is_none());
        assert!(s.turbo_token.is_none());
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        assert_defaults(&settings_from(env(&[])).unwrap());
    }

    #[test]
    fn empty_values_count_as_unset() {
        let s = settings_from(env(&[
            ("S3_ACCESS_KEY", ""),
            ("S3_SECRET_KEY", ""),
            ("S3_ENDPOINT", ""),
            ("TURBO_TOKEN", ""),
            ("HOST", ""),
            ("S3_REGION", ""),
            ("S3_BUCKET_NAME", ""),
        ]))
        .unwrap();
        assert_defaults(&s);
    }

    #[test]
    fn whitespace_only_values_count_as_unset() {
        let s = settings_from(env(&[("TURBO_TOKEN", "  "), ("S3_ENDPOINT", "\t")])).unwrap();
        assert!(s.turbo_token.is_none());
        assert!(s.s3_endpoint.is_none());
    }

    #[test]
    fn empty_port_and_encryption_use_defaults() {
        let s = settings_from(env(&[("PORT", ""), ("S3_SERVER_SIDE_ENCRYPTION", "")])).unwrap();
        assert_eq!(s.port, 8000);
        assert!(s.s3_server_side_encryption.is_none());
    }

    #[test]
    fn reads_set_values() {
        let s = settings_from(env(&[
            ("PORT", "9001"),
            ("HOST", "0.0.0.0"),
            ("S3_ACCESS_KEY", "ak"),
            ("S3_SECRET_KEY", "sk"),
            ("S3_ENDPOINT", "http://localhost:9000"),
            ("S3_USE_PATH_STYLE", "true"),
            ("S3_REGION", "us-east-1"),
            ("S3_BUCKET_NAME", "cache"),
            ("S3_SERVER_SIDE_ENCRYPTION", "aws:kms"),
            ("TURBO_TOKEN", "tok"),
        ]))
        .unwrap();
        assert_eq!(s.port, 9001);
        assert_eq!(s.host, "0.0.0.0");
        assert_eq!(s.s3_access_key.unwrap().expose_secret(), "ak");
        assert_eq!(s.s3_secret_key.unwrap().expose_secret(), "sk");
        assert_eq!(s.s3_endpoint.as_deref(), Some("http://localhost:9000"));
        assert!(s.s3_use_path_style);
        assert_eq!(s.s3_region, "us-east-1");
        assert_eq!(s.s3_bucket_name, "cache");
        assert_eq!(
            s.s3_server_side_encryption,
            Some(S3ServerSideEncryption::AwsKms)
        );
        assert_eq!(s.turbo_token.unwrap().expose_secret(), "tok");
    }

    #[test]
    fn invalid_port_and_encryption_return_errors_without_the_value() {
        let e = settings_from(env(&[("PORT", "abc")])).err().unwrap();
        assert_eq!(
            e.to_string(),
            "PORT is not valid. Expected a port number from 0 to 65535."
        );
        let e = settings_from(env(&[("S3_SERVER_SIDE_ENCRYPTION", "nope")]))
            .err()
            .unwrap();
        assert!(!e.to_string().contains("nope"));
    }

    #[test]
    fn path_style_accepts_any_case() {
        for v in ["TRUE", "True", "yes", "YES", "1"] {
            let s = settings_from(env(&[("S3_USE_PATH_STYLE", v)])).unwrap();
            assert!(s.s3_use_path_style, "{v}");
        }
        for v in ["FALSE", "no", "No", "0"] {
            let s = settings_from(env(&[("S3_USE_PATH_STYLE", v)])).unwrap();
            assert!(!s.s3_use_path_style, "{v}");
        }
    }

    #[test]
    fn invalid_path_style_is_an_error() {
        let e = settings_from(env(&[("S3_USE_PATH_STYLE", "maybe")]))
            .err()
            .unwrap();
        assert!(matches!(
            e,
            SettingsError::Invalid {
                name: "S3_USE_PATH_STYLE",
                ..
            }
        ));
        assert!(e.to_string().contains("S3_USE_PATH_STYLE"));
    }

    #[test]
    fn invalid_port_is_an_error() {
        let e = settings_from(env(&[("PORT", "abc")])).err().unwrap();
        assert!(matches!(e, SettingsError::Invalid { name: "PORT", .. }));
    }

    #[test]
    fn out_of_range_port_is_an_error() {
        let e = settings_from(env(&[("PORT", "70000")])).err().unwrap();
        assert!(matches!(e, SettingsError::Invalid { name: "PORT", .. }));
    }

    #[test]
    fn invalid_encryption_is_an_error() {
        let e = settings_from(env(&[("S3_SERVER_SIDE_ENCRYPTION", "des")]))
            .err()
            .unwrap();
        assert!(matches!(
            e,
            SettingsError::Invalid {
                name: "S3_SERVER_SIDE_ENCRYPTION",
                ..
            }
        ));
    }

    #[test]
    fn errors_do_not_echo_the_value() {
        let e = settings_from(env(&[("PORT", "leaked-secret-value")]))
            .err()
            .unwrap();
        assert!(!e.to_string().contains("leaked-secret-value"));
        assert!(!format!("{e:?}").contains("leaked-secret-value"));
    }

    #[test]
    fn only_access_key_is_an_error() {
        let e = settings_from(env(&[("S3_ACCESS_KEY", "x")])).err();
        assert_eq!(e, Some(SettingsError::HalfSetS3Keys));
    }

    #[test]
    fn only_secret_key_is_an_error() {
        let e = settings_from(env(&[("S3_SECRET_KEY", "x")])).err();
        assert_eq!(e, Some(SettingsError::HalfSetS3Keys));
    }

    #[test]
    fn one_s3_key_with_the_other_empty_is_an_error() {
        let e = settings_from(env(&[("S3_ACCESS_KEY", "x"), ("S3_SECRET_KEY", "")])).err();
        assert_eq!(e, Some(SettingsError::HalfSetS3Keys));
    }

    #[test]
    fn half_set_error_names_both_variables() {
        let msg = SettingsError::HalfSetS3Keys.to_string();
        assert!(msg.contains("S3_ACCESS_KEY"));
        assert!(msg.contains("S3_SECRET_KEY"));
    }

    #[test]
    fn parse_aes256_encryption() {
        let result = "AES256".parse::<S3ServerSideEncryption>();
        assert_eq!(result, Ok(S3ServerSideEncryption::Aes256));
    }

    #[test]
    fn parse_aws_fsx_encryption() {
        let result = "aws:fsx".parse::<S3ServerSideEncryption>();
        assert_eq!(result, Ok(S3ServerSideEncryption::AwsFsx));
    }

    #[test]
    fn parse_aws_kms_encryption() {
        let result = "aws:kms".parse::<S3ServerSideEncryption>();
        assert_eq!(result, Ok(S3ServerSideEncryption::AwsKms));
    }

    #[test]
    fn parse_aws_kms_dsse_encryption() {
        let result = "aws:kms:dsse".parse::<S3ServerSideEncryption>();
        assert_eq!(result, Ok(S3ServerSideEncryption::AwsKmsDsse));
    }

    #[test]
    fn parse_invalid_encryption_returns_error() {
        let result = "invalid".parse::<S3ServerSideEncryption>();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .contains("Invalid S3 server-side encryption value")
        );
    }

    #[test]
    fn encryption_to_string_aes256() {
        assert_eq!(S3ServerSideEncryption::Aes256.to_string(), "AES256");
    }

    #[test]
    fn encryption_to_string_aws_fsx() {
        assert_eq!(S3ServerSideEncryption::AwsFsx.to_string(), "aws:fsx");
    }

    #[test]
    fn encryption_to_string_aws_kms() {
        assert_eq!(S3ServerSideEncryption::AwsKms.to_string(), "aws:kms");
    }

    #[test]
    fn encryption_to_string_aws_kms_dsse() {
        assert_eq!(
            S3ServerSideEncryption::AwsKmsDsse.to_string(),
            "aws:kms:dsse"
        );
    }

    #[test]
    fn encryption_as_ref_str() {
        let encryption = S3ServerSideEncryption::Aes256;
        let s: &str = encryption.as_ref();
        assert_eq!(s, "AES256");
    }
}
