use egui::{Color32, FontId, RichText};

use crate::colors;

// ── Card viewport dimensions ──────────────────────────────────────────────────

pub const CARD_W: f32 = 160.0; // wider than original 128px to fit crypto prices
pub const CARD_H: f32 = 60.0; // tall enough for two text rows (10px name + 20px price)
pub const CARD_GAP: f32 = 6.0;

// ── RateCard ──────────────────────────────────────────────────────────────────

/// A single rate pair tracked by the app.
#[derive(Clone)]
pub struct RateCard {
    #[allow(dead_code)]
    pub symbol: String,
}

impl RateCard {
    pub fn new(symbol: &str) -> Self {
        Self { symbol: symbol.to_string() }
    }
}

// ── Card content drawing ──────────────────────────────────────────────────────

/// Draw the contents of a rate card inside its viewport.
///
/// Layout:
/// ```text
/// ┌────────────────────────┐
/// │ BTC/USD      +2.3%     │  ← display_name (DIM) + change_str (change_color)
/// │ 67,340                 │  ← price_str (price_color; dimmed when stale)
/// └────────────────────────┘
/// ```
///
/// State matrix (caller computes colors / strings):
/// ```text
/// live:              change_color=GREEN/RED/GHOST, price_color=PRIMARY
/// offline (recent):  change_str="offline", change_color=GHOST, price_color=DIM
/// offline (>24h):    change_str="offline", change_color=GHOST, price_color=extra_dim(DIM,0.40)
/// loading:           change_str="···",     change_color=GHOST, price_color=GHOST
///                    price_str="──────"
/// ```
///
/// Returns `(double_clicked, current_window_pos)`.
pub fn draw_card_content(
    ctx: &egui::Context,
    display_name: &str,
    price_str: &str,
    change_str: &str,
    change_color: Color32,
    price_color: Color32,
    opacity: f32,
) -> (bool, Option<egui::Pos2>) {
    let tracked_pos = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min));
    let mut double_clicked = false;

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(colors::card_bg(opacity))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin { left: 10, right: 8, top: 5, bottom: 5 }),
        )
        .show(ctx, |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            ui.spacing_mut().item_spacing.y = 2.0;

            let card_resp = ui.interact(
                ui.max_rect(),
                egui::Id::new("card"),
                egui::Sense::click_and_drag(),
            );
            if card_resp.dragged() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if card_resp.double_clicked() {
                double_clicked = true;
            }

            // Row 1: pair name (left) + change% / status (right)
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(display_name)
                            .font(FontId::monospace(10.0))
                            .color(colors::DIM),
                    )
                    .selectable(false),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(change_str)
                                .font(FontId::monospace(10.0))
                                .color(change_color),
                        )
                        .selectable(false),
                    );
                });
            });

            // Row 2: price (large, left-aligned)
            ui.add(
                egui::Label::new(
                    RichText::new(price_str)
                        .font(FontId::monospace(20.0))
                        .color(price_color),
                )
                .selectable(false),
            );
        });

    (double_clicked, tracked_pos)
}
