use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ── Shared state type ─────────────────────────────────────────────────────────

pub type RateMap = Arc<Mutex<HashMap<String, RateEntry>>>;

// ── RateEntry ─────────────────────────────────────────────────────────────────

/// A single market rate entry in the shared rate map.
///
/// Price semantics:
/// - `usd_is_quote = true` (e.g. BTC-USD, EURUSD=X):
///   `price` = USD per 1 unit of the base (non-USD) currency.
///   Converter: `usd = amount × price` / `result = usd / price`
/// - `usd_is_quote = false` (e.g. USDCNY=X):
///   `price` = quote-currency per 1 USD.
///   Converter: `usd = amount / price` (amount is in the non-USD quote)
///   `result = usd × price`
#[derive(Clone, Debug)]
pub struct RateEntry {
    pub symbol: String,
    pub display_name: String,
    /// Raw `regularMarketPrice` from Yahoo Finance.
    pub price: f64,
    /// Percent change from previous close. `None` when prev_close = 0
    /// (halted trading / new listing) to avoid NaN / inf.
    pub change_pct: Option<f64>,
    /// `true` when the last fetch attempt failed.
    pub stale: bool,
    /// See price semantics in doc comment above.
    pub usd_is_quote: bool,
    /// Unix timestamp of the last *successful* fetch (0 = never fetched).
    pub last_updated: u64,
    /// Last fetch error message (cleared on success).
    pub last_error: Option<String>,
}

impl RateEntry {
    pub fn placeholder(symbol: &str) -> Self {
        Self {
            symbol: symbol.to_string(),
            display_name: display_name_for_symbol(symbol),
            price: 0.0,
            change_pct: None,
            stale: true,
            usd_is_quote: usd_is_quote_for_symbol(symbol),
            last_updated: 0,
            last_error: None,
        }
    }
}

// ── Symbol utilities ──────────────────────────────────────────────────────────

/// Maps a Yahoo Finance symbol to a human-readable display name.
///
/// - `BTC-USD`  → `BTC/USD`  (replace `-` with `/`)
/// - `EURUSD=X` → `EUR/USD`  (strip `=X`, split 6-char base at position 3)
/// - Others     → symbol as-is
pub fn display_name_for_symbol(symbol: &str) -> String {
    if symbol.ends_with("-USD") {
        return symbol.replace('-', "/");
    }
    if let Some(base) = symbol.strip_suffix("=X") {
        if base.len() == 6 {
            return format!("{}/{}", &base[..3], &base[3..]);
        }
        return base.to_string();
    }
    symbol.to_string()
}

/// Returns `true` when USD is the quote (right-side) currency.
///
/// - `BTC-USD`  → `true`  (price in USD per BTC)
/// - `EURUSD=X` → `true`  (price in USD per EUR)
/// - `USDCNY=X` → `false` (price in CNY per USD)
/// - `CADCNY=X` → `false` (neither side is USD; treated as USD-base so
///   the converter skips it cleanly — display is unaffected)
pub fn usd_is_quote_for_symbol(symbol: &str) -> bool {
    if symbol.ends_with("-USD") {
        return true;
    }
    if let Some(base6) = symbol.strip_suffix("=X") {
        if base6.len() == 6 {
            let quote = &base6[3..];
            // USD on the right  → e.g. EURUSD, GBPUSD, AUDUSD
            if quote == "USD" {
                return true;
            }
            // USD on the left   → e.g. USDCNY, USDJPY, USDCAD
            // Cross-rate (no USD at all) → e.g. CADCNY: treat as usd_is_quote=false
            // so the converter math path at least doesn't produce nonsense
            return false;
        }
    }
    true
}

/// Extracts the non-USD currency name from a symbol for display in converter results.
///
/// - `BTC/USD` + `usd_is_quote=true`  → `"BTC"` (left side)
/// - `USD/CNY` + `usd_is_quote=false` → `"CNY"` (right side)
pub fn non_usd_currency(entry: &RateEntry) -> &str {
    let dn = &entry.display_name;
    if let Some(pos) = dn.find('/') {
        if entry.usd_is_quote {
            &dn[..pos]
        } else {
            &dn[pos + 1..]
        }
    } else {
        dn
    }
}

// ── Price formatting ──────────────────────────────────────────────────────────

/// Format a price with adaptive decimal precision.
///
/// ```text
/// price ≥ 1000  →  "67,340"   (0 decimals + thousands separator)
/// price ≥ 100   →  "340"      (0 decimals)
/// price ≥ 0.01  →  "1.0823"   (4 decimals)
/// price < 0.01  →  "0.000012" (6 decimals)
/// ```
pub fn fmt_price(price: f64) -> String {
    if price >= 1000.0 {
        let n = price.round() as u64;
        let s = n.to_string();
        let mut chars: Vec<char> = s.chars().collect();
        let mut i = chars.len() as isize - 3;
        while i > 0 {
            chars.insert(i as usize, ',');
            i -= 3;
        }
        chars.into_iter().collect()
    } else if price >= 100.0 {
        format!("{:.0}", price)
    } else if price >= 0.01 {
        format!("{:.4}", price)
    } else {
        format!("{:.6}", price)
    }
}

/// Format change% with sign prefix. Returns `"···"` when `None` (loading / halted asset).
pub fn fmt_change_pct(pct: Option<f64>) -> String {
    match pct {
        None => "···".to_string(),
        Some(p) if p > 0.0 => format!("+{:.1}%", p),
        Some(p) => format!("{:.1}%", p),
    }
}

/// Returns the display color for a change% value.
pub fn change_pct_color(pct: Option<f64>) -> egui::Color32 {
    match pct {
        Some(p) if p > 0.0 => crate::colors::GREEN,
        Some(p) if p < 0.0 => crate::colors::RED,
        _ => crate::colors::GHOST,
    }
}

// ── Math ──────────────────────────────────────────────────────────────────────

/// Compute percent change from previous close.
///
/// Returns `None` when `prev_close` is zero (halted trading or new listing)
/// to avoid producing NaN or infinity.
pub fn compute_change_pct(price: f64, prev_close: f64) -> Option<f64> {
    if prev_close == 0.0 {
        return None;
    }
    Some((price - prev_close) / prev_close * 100.0)
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ── HTTP fetch ────────────────────────────────────────────────────────────────

/// Fetch price and prev_close from Yahoo Finance.
///
/// **User-Agent is required** — Yahoo Finance returns 401 for non-browser UAs.
fn fetch_yahoo(symbol: &str) -> Result<(f64, f64), String> {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}");
    let response = ureq::get(&url)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| format!("request: {e}"))?;

    let body: serde_json::Value =
        response.into_json().map_err(|e| format!("json: {e}"))?;
    parse_yahoo_response(&body)
}

/// Parse `chart.result[0].meta.regularMarketPrice` and `previousClose`.
pub fn parse_yahoo_response(body: &serde_json::Value) -> Result<(f64, f64), String> {
    let meta = body
        .get("chart")
        .and_then(|c| c.get("result"))
        .and_then(|r| r.get(0))
        .and_then(|e| e.get("meta"))
        .ok_or("missing chart.result[0].meta")?;

    let price = meta
        .get("regularMarketPrice")
        .and_then(|v| v.as_f64())
        .ok_or("missing regularMarketPrice")?;

    let prev_close = meta
        .get("previousClose")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    Ok((price, prev_close))
}

/// Validate a symbol by fetching it with a short 5s timeout.
/// Returns `true` if Yahoo returns parseable data.
pub fn validate_symbol(symbol: &str) -> bool {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{symbol}");
    let Ok(response) = ureq::get(&url)
        .set("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .set("Accept", "application/json")
        .timeout(Duration::from_secs(5))
        .call()
    else {
        return false;
    };
    let Ok(body) = response.into_json::<serde_json::Value>() else {
        return false;
    };
    parse_yahoo_response(&body).is_ok()
}

// ── Fallback fetch ────────────────────────────────────────────────────────────

/// Binance 24hr ticker for crypto pairs (when Yahoo is unreachable).
/// `BTC-USD` → symbol `BTCUSDT`.
fn fetch_binance(symbol: &str) -> Result<(f64, f64), String> {
    let binance_sym = symbol
        .strip_suffix("-USD")
        .map(|base| format!("{base}USDT"))
        .ok_or("not a -USD symbol")?;
    let url =
        format!("https://api.binance.com/api/v3/ticker/24hr?symbol={binance_sym}");
    let body: serde_json::Value = ureq::get(&url)
        .set("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| format!("binance: {e}"))?
        .into_json()
        .map_err(|e| format!("binance json: {e}"))?;

    let price = body
        .get("lastPrice")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .ok_or("missing lastPrice")?;
    let prev = body
        .get("prevClosePrice")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    Ok((price, prev))
}

/// open.er-api.com for forex pairs (when Yahoo is unreachable).
fn fetch_open_er(symbol: &str) -> Result<(f64, f64), String> {
    let base6 = symbol.strip_suffix("=X").ok_or("not a =X symbol")?;
    if base6.len() != 6 {
        return Err("unexpected symbol length".to_string());
    }
    let (base, quote) = (&base6[..3], &base6[3..]);

    let body: serde_json::Value = ureq::get("https://open.er-api.com/v6/latest/USD")
        .set("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(10))
        .call()
        .map_err(|e| format!("er-api: {e}"))?
        .into_json()
        .map_err(|e| format!("er-api json: {e}"))?;

    let rates = body.get("rates").ok_or("missing rates")?;

    if base == "USD" {
        // USDCNY=X: price = CNY per USD
        let price = rates
            .get(quote)
            .and_then(|v| v.as_f64())
            .ok_or_else(|| format!("no rate for {quote}"))?;
        Ok((price, price)) // open.er-api has no prev_close
    } else if quote == "USD" {
        // EURUSD=X: price = USD per EUR = 1 / (EUR per USD rate)
        let rate = rates
            .get(base)
            .and_then(|v| v.as_f64())
            .ok_or_else(|| format!("no rate for {base}"))?;
        if rate == 0.0 {
            return Err("zero rate".to_string());
        }
        Ok((1.0 / rate, 1.0 / rate))
    } else {
        Err("cross-rate not supported in fallback".to_string())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DataSource {
    Yahoo,
    Fallback,
}

fn fetch_pair(symbol: &str, source: DataSource) -> Result<(f64, f64), String> {
    match source {
        DataSource::Yahoo => fetch_yahoo(symbol),
        DataSource::Fallback => {
            if symbol.ends_with("-USD") {
                fetch_binance(symbol)
            } else {
                fetch_open_er(symbol)
            }
        }
    }
}

// ── Cache ─────────────────────────────────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedEntry {
    symbol: String,
    price: f64,
    change_pct: Option<f64>,
    last_updated: u64,
}

pub fn load_cache() -> HashMap<String, RateEntry> {
    let Some(path) = crate::config::cache_path() else {
        return HashMap::new();
    };
    let Ok(data) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(entries): Result<Vec<CachedEntry>, _> = serde_json::from_str(&data) else {
        return HashMap::new();
    };
    entries
        .into_iter()
        .map(|e| {
            let entry = RateEntry {
                display_name: display_name_for_symbol(&e.symbol),
                usd_is_quote: usd_is_quote_for_symbol(&e.symbol),
                symbol: e.symbol.clone(),
                price: e.price,
                change_pct: e.change_pct,
                stale: true, // cache entries start stale; cleared on first successful fetch
                last_updated: e.last_updated,
                last_error: None,
            };
            (e.symbol, entry)
        })
        .collect()
}

fn save_cache(map: &HashMap<String, RateEntry>) {
    let Some(path) = crate::config::cache_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let entries: Vec<CachedEntry> = map
        .values()
        .filter(|e| e.last_updated > 0)
        .map(|e| CachedEntry {
            symbol: e.symbol.clone(),
            price: e.price,
            change_pct: e.change_pct,
            last_updated: e.last_updated,
        })
        .collect();
    if let Ok(json) = serde_json::to_string(&entries) {
        let _ = std::fs::write(path, json);
    }
}

// ── Background poller ─────────────────────────────────────────────────────────

/// Start the single background polling thread.
///
/// Architecture:
/// ```text
/// loop:
///   read pairs list (under lock, then release)
///   for each symbol: fetch → update RateMap
///   save cache (once per cycle)
///   sleep 60s in 500ms steps (checks stop/refresh flags frequently)
/// ```
///
/// Switches from Yahoo to Fallback after 3 consecutive all-fail cycles.
/// Set `refresh_now` to skip the sleep and fetch immediately.
pub fn start_poller(
    pairs: Arc<Mutex<Vec<String>>>,
    rates: RateMap,
    stop: Arc<AtomicBool>,
    refresh_now: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut consecutive_all_fail: u32 = 0;
        let mut source = DataSource::Yahoo;

        loop {
            let current_pairs: Vec<String> = pairs.lock().unwrap().clone();
            let mut any_success = false;

            for symbol in &current_pairs {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                match fetch_pair(symbol, source) {
                    Ok((price, prev_close)) => {
                        any_success = true;
                        let now = unix_now();
                        let mut map = rates.lock().unwrap();
                        let entry = map
                            .entry(symbol.clone())
                            .or_insert_with(|| RateEntry::placeholder(symbol));
                        entry.price = price;
                        entry.change_pct = compute_change_pct(price, prev_close);
                        entry.stale = false;
                        entry.last_updated = now;
                        entry.last_error = None;
                    }
                    Err(e) => {
                        eprintln!("[h-rate] fetch {symbol} failed: {e}");
                        let mut map = rates.lock().unwrap();
                        let entry = map
                            .entry(symbol.clone())
                            .or_insert_with(|| RateEntry::placeholder(symbol));
                        entry.stale = true;
                        entry.last_error = Some(e);
                    }
                }
            }

            if !any_success && !current_pairs.is_empty() {
                consecutive_all_fail += 1;
                if consecutive_all_fail >= 3 {
                    source = DataSource::Fallback;
                }
            } else {
                consecutive_all_fail = 0;
                // Don't auto-switch back to Yahoo to avoid oscillation
            }

            // Save cache after each complete cycle
            {
                let map = rates.lock().unwrap();
                save_cache(&map);
            }

            // Sleep 60s in short steps; bail early if stop or refresh_now is set
            for _ in 0..120 {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if refresh_now.swap(false, Ordering::Relaxed) {
                    break; // skip rest of sleep, fetch immediately
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    })
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── live network fetch (run with: cargo test -- --ignored) ────────────────

    #[test]
    #[ignore]
    fn live_fetch_btc_usd() {
        let result = fetch_yahoo("BTC-USD");
        println!("BTC-USD: {:?}", result);
        assert!(result.is_ok(), "fetch failed: {:?}", result);
        let (price, prev) = result.unwrap();
        assert!(price > 1000.0, "price too low: {price}");
        assert!(prev > 0.0, "prev_close is 0");
    }

    #[test]
    #[ignore]
    fn live_fetch_usdcny() {
        let result = fetch_yahoo("USDCNY=X");
        println!("USDCNY=X: {:?}", result);
        assert!(result.is_ok(), "fetch failed: {:?}", result);
        let (price, _) = result.unwrap();
        assert!(price > 5.0 && price < 10.0, "unexpected rate: {price}");
    }

    // ── display_name_for_symbol ───────────────────────────────────────────────

    #[test]
    fn display_name_crypto() {
        assert_eq!(display_name_for_symbol("BTC-USD"), "BTC/USD");
        assert_eq!(display_name_for_symbol("ETH-USD"), "ETH/USD");
        assert_eq!(display_name_for_symbol("BNB-USD"), "BNB/USD");
    }

    #[test]
    fn display_name_forex_usd_quote() {
        assert_eq!(display_name_for_symbol("EURUSD=X"), "EUR/USD");
        assert_eq!(display_name_for_symbol("GBPUSD=X"), "GBP/USD");
    }

    #[test]
    fn display_name_forex_usd_base() {
        assert_eq!(display_name_for_symbol("USDCNY=X"), "USD/CNY");
        assert_eq!(display_name_for_symbol("USDJPY=X"), "USD/JPY");
        assert_eq!(display_name_for_symbol("USDHKD=X"), "USD/HKD");
    }

    #[test]
    fn display_name_unknown_passthrough() {
        assert_eq!(display_name_for_symbol("NOTREAL"), "NOTREAL");
    }

    // ── usd_is_quote_for_symbol ───────────────────────────────────────────────

    #[test]
    fn usd_quote_for_crypto() {
        assert!(usd_is_quote_for_symbol("BTC-USD"));
        assert!(usd_is_quote_for_symbol("ETH-USD"));
    }

    #[test]
    fn usd_quote_for_eur_base_forex() {
        assert!(usd_is_quote_for_symbol("EURUSD=X"));
        assert!(usd_is_quote_for_symbol("GBPUSD=X"));
    }

    #[test]
    fn usd_base_for_usdxxx_forex() {
        assert!(!usd_is_quote_for_symbol("USDCNY=X"));
        assert!(!usd_is_quote_for_symbol("USDJPY=X"));
    }

    // ── compute_change_pct ────────────────────────────────────────────────────

    #[test]
    fn change_pct_positive() {
        let pct = compute_change_pct(110.0, 100.0).unwrap();
        assert!((pct - 10.0).abs() < 0.001, "expected 10%, got {pct}");
    }

    #[test]
    fn change_pct_negative() {
        let pct = compute_change_pct(90.0, 100.0).unwrap();
        assert!((pct - (-10.0)).abs() < 0.001, "expected -10%, got {pct}");
    }

    #[test]
    fn change_pct_zero_prev_close_is_none() {
        assert!(
            compute_change_pct(67340.0, 0.0).is_none(),
            "div-by-zero must return None"
        );
    }

    #[test]
    fn change_pct_equal_prices_is_zero() {
        let pct = compute_change_pct(100.0, 100.0).unwrap();
        assert!(pct.abs() < 0.001, "expected 0%, got {pct}");
    }

    // ── fmt_price ─────────────────────────────────────────────────────────────

    #[test]
    fn fmt_price_thousands_commas() {
        assert_eq!(fmt_price(67340.0), "67,340");
        assert_eq!(fmt_price(1_234_567.0), "1,234,567");
    }

    #[test]
    fn fmt_price_hundreds_no_decimals() {
        assert_eq!(fmt_price(340.0), "340");
        assert_eq!(fmt_price(100.0), "100");
    }

    #[test]
    fn fmt_price_forex_four_decimals() {
        assert_eq!(fmt_price(1.0823), "1.0823");
        assert_eq!(fmt_price(7.1234), "7.1234");
    }

    #[test]
    fn fmt_price_small_four_decimals() {
        assert_eq!(fmt_price(0.1234), "0.1234");
    }

    #[test]
    fn fmt_price_micro_six_decimals() {
        assert_eq!(fmt_price(0.000012), "0.000012");
    }

    // ── parse_yahoo_response ──────────────────────────────────────────────────

    #[test]
    fn parse_valid_response() {
        let json = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {
                        "regularMarketPrice": 67340.5,
                        "previousClose": 65832.1
                    }
                }]
            }
        });
        let (price, prev) = parse_yahoo_response(&json).unwrap();
        assert!((price - 67340.5).abs() < 0.001);
        assert!((prev - 65832.1).abs() < 0.001);
    }

    #[test]
    fn parse_null_result_returns_err() {
        let json = serde_json::json!({"chart": {"result": null}});
        assert!(parse_yahoo_response(&json).is_err());
    }

    #[test]
    fn parse_missing_price_returns_err() {
        let json = serde_json::json!({
            "chart": {"result": [{"meta": {"previousClose": 100.0}}]}
        });
        assert!(parse_yahoo_response(&json).is_err());
    }

    #[test]
    fn parse_missing_prev_close_defaults_zero() {
        let json = serde_json::json!({
            "chart": {"result": [{"meta": {"regularMarketPrice": 67340.5}}]}
        });
        let (price, prev) = parse_yahoo_response(&json).unwrap();
        assert!((price - 67340.5).abs() < 0.001);
        assert_eq!(prev, 0.0);
    }

    // ── converter bridge formulas ─────────────────────────────────────────────

    #[test]
    fn bridge_btc_to_usd_amount() {
        // BTC-USD: usd_is_quote=true, price=67340
        // 1 BTC → 67340 USD
        let price = 67340.0_f64;
        let usd = 1.0 * price; // usd_is_quote=true: usd = amount * price
        assert!((usd - 67340.0).abs() < 0.001);
    }

    #[test]
    fn bridge_cny_to_usd_amount() {
        // USDCNY=X: usd_is_quote=false, price=7.12 (CNY per USD)
        // 712 CNY → 100 USD
        let price = 7.12_f64;
        let usd = 712.0 / price; // usd_is_quote=false: usd = amount / price
        assert!((usd - 100.0).abs() < 0.01);
    }

    #[test]
    fn bridge_eur_to_cny_cross_rate() {
        // EUR→CNY via USD:
        // EURUSD=X (usd_is_quote=true, price=1.08): 100 EUR = 108 USD
        // USDCNY=X (usd_is_quote=false, price=7.12): 108 USD = 768.96 CNY
        let eur_price = 1.08_f64;
        let cny_price = 7.12_f64;
        let amount_eur = 100.0_f64;
        let usd = amount_eur * eur_price;     // usd_is_quote=true
        let cny = usd * cny_price;            // usd_is_quote=false: result = usd * price
        assert!((cny - 768.96).abs() < 0.01);
    }
}
