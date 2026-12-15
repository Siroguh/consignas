use laravel::config::Section;
use std::net::{AddrParseError, IpAddr};
use std::str::FromStr;

#[derive(Clone, Section)]
pub struct TerminalAccess {
    #[env("CF_ACCESS_TEAM")]
    pub team: Option<String>,
    #[env("CF_ACCESS_AUD")]
    pub audience: Option<String>,
    #[env("TERMINAL_DEV_KEY")]
    pub dev_key: Option<String>,
    #[env("TERMINAL_DEV_LOGIN")]
    pub dev_login: Option<String>,
}

#[derive(Clone, Section)]
pub struct ReverseProxy {
    #[env("TRUSTED_PROXIES")]
    pub trusted_proxies: Option<TrustedProxies>,
}

#[derive(Clone)]
pub struct TrustedProxies(pub Vec<IpAddr>);

impl FromStr for TrustedProxies {
    type Err = AddrParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .split(',')
            .map(|address| address.trim().parse())
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Clone, Section)]
pub struct HomeAssistant {
    #[env("HA_INGEST_SOURCE_ID")]
    pub source_id: Option<i64>,
    #[env("HA_INGEST_TOKEN_SHA256")]
    pub token_sha256: Option<String>,
}
