use egui::{Align2, Color32, FontId, pos2};

use crate::colors;

// ── Card viewport dimensions ──────────────────────────────────────────────────

pub const CARD_W: f32 = 160.0;
pub const CARD_H: f32 = 64.0; // 8 top + 14 name + 4 gap + 24 price + 14 spare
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
/// Uses `Painter::text()` to position both rows at exact pixel coordinates,
/// bypassing egui's layout engine (which caused the price row to be clipped
/// when nested `right_to_left` consumed all available height).
///
/// Layout (all values in logical pixels / points):
/// ```text
/// ┌────────────────────────────────────────┐
/// │ BTC/USD                        +2.3%   │  y = top + 8  (10pt)
/// │ 67,340                                 │  y = top + 26 (20pt)
/// └────────────────────────────────────────┘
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
    text_opacity: f32,
) -> (bool, Option<egui::Pos2>) {
    let tracked_pos = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min));
    let mut double_clicked = false;

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(colors::card_bg(opacity))
                .corner_radius(egui::CornerRadius::same(10)),
        )
        .show(ctx, |ui| {
            ui.set_opacity(text_opacity);
            ui.style_mut().interaction.selectable_labels = false;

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

            let painter = ui.painter();
            let r = ui.max_rect();

            // Row 1 — name (left) at top + 8, change% (right) at same y
            let name_y = r.min.y + 8.0;
            painter.text(
                pos2(r.min.x + 10.0, name_y),
                Align2::LEFT_TOP,
                display_name,
                FontId::monospace(10.0),
                colors::DIM,
            );
            painter.text(
                pos2(r.max.x - 8.0, name_y),
                Align2::RIGHT_TOP,
                change_str,
                FontId::monospace(10.0),
                change_color,
            );

            // Row 2 — price (left) at top + 26
            painter.text(
                pos2(r.min.x + 10.0, r.min.y + 26.0),
                Align2::LEFT_TOP,
                price_str,
                FontId::monospace(20.0),
                price_color,
            );
        });

    (double_clicked, tracked_pos)
}
