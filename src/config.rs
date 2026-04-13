use std::collections::HashMap;
use std::path::PathBuf;

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Config {
    /// Ordered list of Yahoo Finance symbols to display as rate cards.
    #[serde(default = "default_pairs")]
    pub pairs: Vec<String>,
    /// Saved window positions keyed by symbol: [x, y] in screen pixels.
    #[serde(default)]
    pub positions: HashMap<String, [f32; 2]>,
    /// Card background opacity 0.0–1.0 (default 0.70).
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    /// Card text opacity 0.0–1.0 (default 1.0).
    #[serde(default = "default_text_opacity")]
    pub text_opacity: f32,
}

fn default_opacity() -> f32 {
    0.70
}

fn default_text_opacity() -> f32 {
    1.0
}

fn default_pairs() -> Vec<String> {
    [
        // Crypto
        "BTC-USD",
        "ETH-USD",
        // CAD pairs (user-requested)
        "USDCAD=X", // USD/CAD — how many loonies per dollar
        "CADCNY=X", // CAD/CNY cross-rate
        // Major forex
        "USDCNY=X", // USD/CNY
        "EURUSD=X", // EUR/USD
        "GBPUSD=X", // GBP/USD
        "USDJPY=X", // USD/JPY
        "AUDUSD=X", // AUD/USD
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pairs: default_pairs(),
            positions: HashMap::new(),
            opacity: default_opacity(),
            text_opacity: default_text_opacity(),
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("h-rate").join("config.toml"))
}

pub fn cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("h-rate").join("rate-cache.json"))
}

pub fn load() -> Config {
    config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &Config) {
    let Some(path) = config_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(s) = toml::to_string(cfg) {
        let _ = std::fs::write(path, s);
    }
}
