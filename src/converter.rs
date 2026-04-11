use std::collections::HashMap;

use egui::{FontId, RichText, Ui};

use crate::{colors, rate};

// ── ConverterState ────────────────────────────────────────────────────────────

/// Currency converter using the USD bridge.
///
/// Each pair's "amount" is in its non-USD currency:
/// - BTC-USD (usd_is_quote=true):  amount in BTC  → `usd = amount × price`
/// - USDCNY=X (usd_is_quote=false): amount in CNY → `usd = amount / price`
/// - EURUSD=X (usd_is_quote=true): amount in EUR  → `usd = amount × price`
///
/// Cross-rate: From → USD → To.
pub struct ConverterState {
    pub from_symbol: String,
    pub to_symbol: String,
    amount_str: String,
    result: Option<String>,
    error: Option<String>,
    initialized: bool,
}

impl Default for ConverterState {
    fn default() -> Self {
        Self {
            from_symbol: "BTC-USD".to_string(),
            to_symbol: "USDCNY=X".to_string(),
            amount_str: "1".to_string(),
            result: None,
            error: None,
            initialized: false,
        }
    }
}

impl ConverterState {
    /// Draw the converter widget.
    /// `rates` is the current rate snapshot from the app.
    pub fn draw(&mut self, ui: &mut Ui, rates: &HashMap<String, rate::RateEntry>) {
        if !self.initialized {
            self.initialized = true;
            self.do_convert(rates);
        }

        // Snapshot state before drawing to detect changes for auto-convert
        let prev_from = self.from_symbol.clone();
        let prev_to = self.to_symbol.clone();
        let prev_amount = self.amount_str.clone();

        ui.add_space(4.0);

        // FROM dropdown — shows human-readable display name
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("From:").font(FontId::monospace(10.0)).color(colors::DIM),
            );
            let mut symbols: Vec<String> = rates.keys().cloned().collect();
            symbols.sort();
            let from_display = rate::display_name_for_symbol(&self.from_symbol);
            egui::ComboBox::from_id_salt("conv_from")
                .selected_text(
                    RichText::new(&from_display)
                        .font(FontId::monospace(10.0))
                        .color(colors::PRIMARY),
                )
                .width(140.0)
                .show_ui(ui, |ui| {
                    for sym in &symbols {
                        let display = rate::display_name_for_symbol(sym);
                        ui.selectable_value(
                            &mut self.from_symbol,
                            sym.clone(),
                            RichText::new(&display)
                                .font(FontId::monospace(10.0))
                                .color(colors::DIM),
                        );
                    }
                });
        });

        ui.add_space(2.0);

        // AMOUNT
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Amount:").font(FontId::monospace(10.0)).color(colors::DIM),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.amount_str)
                    .desired_width(90.0)
                    .font(FontId::monospace(11.0)),
            );
        });

        ui.add_space(4.0);

        // ⇄ Swap From ↔ To
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("⇄  swap").font(FontId::monospace(9.0)).color(colors::DIM),
                    )
                    .frame(true),
                )
                .clicked()
            {
                std::mem::swap(&mut self.from_symbol, &mut self.to_symbol);
            }
        });

        ui.add_space(4.0);

        // TO dropdown — shows human-readable display name
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("   To:").font(FontId::monospace(10.0)).color(colors::DIM),
            );
            let mut symbols: Vec<String> = rates.keys().cloned().collect();
            symbols.sort();
            let to_display = rate::display_name_for_symbol(&self.to_symbol);
            egui::ComboBox::from_id_salt("conv_to")
                .selected_text(
                    RichText::new(&to_display)
                        .font(FontId::monospace(10.0))
                        .color(colors::PRIMARY),
                )
                .width(140.0)
                .show_ui(ui, |ui| {
                    for sym in &symbols {
                        let display = rate::display_name_for_symbol(sym);
                        ui.selectable_value(
                            &mut self.to_symbol,
                            sym.clone(),
                            RichText::new(&display)
                                .font(FontId::monospace(10.0))
                                .color(colors::DIM),
                        );
                    }
                });
        });

        ui.add_space(6.0);

        // Check data availability
        let from_ready =
            rates.get(&self.from_symbol).map(|e| e.price > 0.0).unwrap_or(false);
        let to_ready =
            rates.get(&self.to_symbol).map(|e| e.price > 0.0).unwrap_or(false);
        let data_ready = from_ready && to_ready;

        // Auto-convert when any input changes
        let changed = self.from_symbol != prev_from
            || self.to_symbol != prev_to
            || self.amount_str != prev_amount;
        if changed && data_ready {
            self.do_convert(rates);
        }

        // Manual convert button (always available as a fallback)
        if data_ready {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("  Convert  ")
                            .font(FontId::monospace(10.0))
                            .color(colors::PRIMARY),
                    )
                    .frame(true),
                )
                .clicked()
            {
                self.do_convert(rates);
            }
        } else {
            ui.add_enabled(
                false,
                egui::Button::new(
                    RichText::new("  Convert  ")
                        .font(FontId::monospace(10.0))
                        .color(colors::GHOST),
                )
                .frame(true),
            );
        }

        ui.add_space(6.0);

        if !data_ready {
            ui.label(
                RichText::new("waiting for data...")
                    .font(FontId::monospace(10.0))
                    .color(colors::GHOST),
            );
        } else if let Some(result) = &self.result {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Result:")
                        .font(FontId::monospace(10.0))
                        .color(colors::DIM),
                );
                ui.label(
                    RichText::new(result).font(FontId::monospace(13.0)).color(colors::GOLD),
                );
            });
            // Route hint
            let from_display = rate::display_name_for_symbol(&self.from_symbol);
            let to_display = rate::display_name_for_symbol(&self.to_symbol);
            ui.label(
                RichText::new(format!("{from_display} → {to_display}"))
                    .font(FontId::monospace(8.0))
                    .color(colors::GHOST),
            );
        }

        if let Some(err) = &self.error {
            ui.label(
                RichText::new(err).font(FontId::monospace(10.0)).color(colors::ERROR),
            );
        }
    }

    fn do_convert(&mut self, rates: &HashMap<String, rate::RateEntry>) {
        self.result = None;
        self.error = None;

        let outcome = (|| -> Result<String, String> {
            let amount: f64 = self
                .amount_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid amount: '{}'", self.amount_str))?;

            let from = rates
                .get(&self.from_symbol)
                .ok_or_else(|| format!("no data for {}", self.from_symbol))?;
            let to = rates
                .get(&self.to_symbol)
                .ok_or_else(|| format!("no data for {}", self.to_symbol))?;

            if from.price == 0.0 || to.price == 0.0 {
                return Err("rate not loaded yet".to_string());
            }

            // Step 1: amount of from's non-USD currency → USD
            let usd = if from.usd_is_quote {
                amount * from.price // e.g. 1 BTC × 67340 = 67340 USD
            } else {
                amount / from.price // e.g. 712 CNY / 7.12 = 100 USD
            };

            // Step 2: USD → to's non-USD currency
            let result_amount = if to.usd_is_quote {
                usd / to.price // e.g. 108 USD / 1.08 = 100 EUR
            } else {
                usd * to.price // e.g. 100 USD × 7.12 = 712 CNY
            };

            let to_currency = rate::non_usd_currency(to);
            Ok(format!("{} {to_currency}", rate::fmt_price(result_amount)))
        })();

        match outcome {
            Ok(s) => self.result = Some(s),
            Err(e) => self.error = Some(e),
        }
    }
}
