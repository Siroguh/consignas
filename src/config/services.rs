use laravel::config::Section;

#[derive(Clone, Section)]
pub struct ReverseProxy {
    #[env("TRUSTED_PROXIES")]
    pub trusted_proxies: Option<String>,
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
