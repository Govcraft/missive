use acton_service::prelude::*;

use crate::jmap::JmapUrl;

fn default_page_size() -> usize {
    50
}

fn default_webhook_state_dir() -> std::path::PathBuf {
    ".missive-webhooks".into()
}

fn default_ping_interval() -> u32 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissiveConfig {
    pub jmap_url: JmapUrl,
    #[serde(default = "default_page_size")]
    pub page_size: usize,
    #[serde(default)]
    pub webhook: Option<WebhookConfig>,
}

impl Default for MissiveConfig {
    fn default() -> Self {
        Self {
            jmap_url: JmapUrl::default(),
            page_size: default_page_size(),
            webhook: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookConfig {
    pub url: String,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub jmap_username: String,
    #[serde(default)]
    pub jmap_password: String,
    #[serde(default)]
    pub include_body: bool,
    #[serde(default = "default_ping_interval")]
    pub ping_interval: u32,
    #[serde(default = "default_webhook_state_dir")]
    pub state_dir: std::path::PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jmap::JmapUrl;

    #[test]
    fn default_config_has_expected_values() {
        let config = MissiveConfig::default();
        assert!(config.jmap_url.is_empty());
        assert_eq!(config.page_size, 50);
    }

    #[test]
    fn jmap_url_from_str() {
        let url = JmapUrl::from("https://mail.example.com");
        assert_eq!(url.as_str(), "https://mail.example.com");
        assert!(!url.is_empty());
    }
}
