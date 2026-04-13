use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Instant;

use egui::{FontId, RichText};

use crate::{
    clock::{self, RateCard, CARD_GAP, CARD_H, CARD_W},
    colors,
    config,
    converter::ConverterState,
    rate::{self, RateMap},
};

// ── Settings tab ──────────────────────────────────────────────────────────────

#[derive(PartialEq)]
enum SettingsTab {
    Pairs,
    Converter,
    Appearance,
}

// ── Validate-on-add ───────────────────────────────────────────────────────────

struct PendingValidation {
    symbol: String,
    rx: std::sync::mpsc::Receiver<bool>,
}

// ── HRateApp ──────────────────────────────────────────────────────────────────

pub struct HRateApp {
    /// Local copy of the pairs list (source of truth for config).
    pairs: Vec<String>,
    /// Shared with the background poller thread.
    pairs_arc: Arc<Mutex<Vec<String>>>,
    /// Shared rate data updated by the poller.
    rates: RateMap,
    /// Local snapshot refreshed via `try_lock` each frame.
    rates_snapshot: HashMap<String, rate::RateEntry>,
    /// Stop flag for the poller thread.
    poller_stop: Arc<AtomicBool>,
    /// Set to true to wake the poller and fetch immediately.
    refresh_now: Arc<AtomicBool>,
    /// Handle to join the poller on drop.
    poller_handle: Option<std::thread::JoinHandle<()>>,
    /// In-flight symbol validation (validate-on-add).
    pending_validation: Option<PendingValidation>,
    /// Input buffer for the "add pair" text field.
    new_pair_input: String,
    /// Validation error with timestamp for auto-dismiss after 3 s.
    validation_error: Option<(String, Instant)>,
    show_settings: bool,
    active_tab: SettingsTab,
    converter: ConverterState,
    /// Saved window positions per symbol.
    positions: HashMap<String, egui::Pos2>,
    /// Symbols that have had `with_position()` applied this session.
    shown: HashSet<String>,
    opacity: f32,
    text_opacity: f32,
    config_dirty: bool,
    /// Frames remaining to call DWM transparency fix (Windows only).
    dwm_pending: u8,
    want_quit: bool,
    quit_id: String,
    settings_id: String,
}

impl HRateApp {
    pub fn new(quit_id: String, settings_id: String) -> Self {
        let cfg = config::load();

        // Pre-populate rates from cache so cards show stale data immediately
        let cached = rate::load_cache();
        let mut rates_map = HashMap::new();
        for sym in &cfg.pairs {
            let entry = cached
                .get(sym)
                .cloned()
                .unwrap_or_else(|| rate::RateEntry::placeholder(sym));
            rates_map.insert(sym.clone(), entry);
        }

        let rates: RateMap = Arc::new(Mutex::new(rates_map));
        let rates_snapshot = rates.lock().unwrap().clone();
        let pairs_arc = Arc::new(Mutex::new(cfg.pairs.clone()));
        let poller_stop = Arc::new(AtomicBool::new(false));
        let refresh_now = Arc::new(AtomicBool::new(false));
        let poller_handle = rate::start_poller(
            pairs_arc.clone(),
            rates.clone(),
            poller_stop.clone(),
            refresh_now.clone(),
        );

        let positions = cfg
            .positions
            .iter()
            .map(|(k, &[x, y])| (k.clone(), egui::pos2(x, y)))
            .collect();

        Self {
            pairs: cfg.pairs,
            pairs_arc,
            rates,
            rates_snapshot,
            poller_stop,
            refresh_now,
            poller_handle: Some(poller_handle),
            pending_validation: None,
            new_pair_input: String::new(),
            validation_error: None,
            show_settings: false,
            active_tab: SettingsTab::Pairs,
            converter: ConverterState::default(),
            positions,
            shown: HashSet::new(),
            opacity: cfg.opacity,
            text_opacity: cfg.text_opacity,
            config_dirty: false,
            dwm_pending: 3,
            want_quit: false,
            quit_id,
            settings_id,
        }
    }

    fn save_config(&mut self) {
        let positions =
            self.positions.iter().map(|(k, p)| (k.clone(), [p.x, p.y])).collect();
        config::save(&config::Config {
            pairs: self.pairs.clone(),
            positions,
            opacity: self.opacity,
            text_opacity: self.text_opacity,
        });
        self.config_dirty = false;
    }

    /// Compute the card display strings and colors for a rate entry.
    ///
    /// State matrix:
    /// ```text
    /// loading:          price == 0   → "──────" GHOST, "···" GHOST
    /// offline recent:   stale, age ≤ 24h → price DIM, "offline" GHOST
    /// offline stale:    stale, age > 24h → price extra_dim(DIM,0.40), "offline" GHOST
    /// live:             not stale    → price PRIMARY, change% GREEN/RED/GHOST
    /// ```
    fn card_display(
        entry: &rate::RateEntry,
    ) -> (String, egui::Color32, String, egui::Color32) {
        let age = rate::unix_now().saturating_sub(entry.last_updated);
        const DAY_SECS: u64 = 86_400;

        if entry.price == 0.0 {
            // Loading — no data yet
            return (
                "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}".to_string(),
                colors::GHOST,
                "\u{00B7}\u{00B7}\u{00B7}".to_string(),
                colors::GHOST,
            );
        }

        if entry.stale {
            let price_color = if age > DAY_SECS {
                colors::extra_dim(colors::DIM, 0.40)
            } else {
                colors::DIM
            };
            return (
                rate::fmt_price(entry.price),
                price_color,
                "offline".to_string(),
                colors::GHOST,
            );
        }

        (
            rate::fmt_price(entry.price),
            colors::PRIMARY,
            rate::fmt_change_pct(entry.change_pct),
            rate::change_pct_color(entry.change_pct),
        )
    }

    // ── Settings panel ────────────────────────────────────────────────────────
    //
    //  [ PAIRS ]  [ CONVERTER ]  [ APPEARANCE ]
    //  ──────────────────────────────────────────
    //  (tab content)
    //
    //  ──────────────────────────────────────────
    //  [ Quit ]

    fn draw_settings_ui(&mut self, ui: &mut egui::Ui) {
        // ── Tab bar ───────────────────────────────────────────────────────────
        ui.horizontal(|ui| {
            for (tab, label) in [
                (SettingsTab::Pairs, "PAIRS"),
                (SettingsTab::Converter, "CONVERTER"),
                (SettingsTab::Appearance, "APPEARANCE"),
            ] {
                let active = self.active_tab == tab;
                let color = if active { colors::PRIMARY } else { colors::DIM };
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(label).font(FontId::monospace(11.0)).color(color),
                        )
                        .fill(if active {
                            egui::Color32::from_rgba_unmultiplied(55, 40, 18, 200)
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .frame(true),
                    )
                    .clicked()
                {
                    self.active_tab = tab;
                }
            }
        });

        ui.add(egui::Separator::default().spacing(6.0));
        ui.add_space(2.0);

        match self.active_tab {
            SettingsTab::Pairs => self.draw_pairs_tab(ui),
            SettingsTab::Converter => self.draw_converter_tab(ui),
            SettingsTab::Appearance => self.draw_appearance_tab(ui),
        }

        ui.add_space(16.0);
        ui.add(egui::Separator::default().spacing(6.0));

        // ── Quit ──────────────────────────────────────────────────────────────
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Quit").font(FontId::monospace(10.0)).color(colors::ERROR),
                )
                .frame(true),
            )
            .clicked()
        {
            self.want_quit = true;
        }
    }

    fn draw_pairs_tab(&mut self, ui: &mut egui::Ui) {
        // ── Pairs list ────────────────────────────────────────────────────────
        let mut remove_idx: Option<usize> = None;

        if self.pairs.is_empty() {
            ui.label(
                RichText::new("no pairs added yet.")
                    .font(FontId::monospace(10.0))
                    .color(colors::GHOST),
            );
            ui.add_space(4.0);
        } else {
            for (i, sym) in self.pairs.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("\u{2715}")
                                    .font(FontId::monospace(9.0))
                                    .color(colors::ERROR),
                            )
                            .frame(true),
                        )
                        .clicked()
                    {
                        remove_idx = Some(i);
                    }
                    ui.add_space(4.0);
                    let display = rate::display_name_for_symbol(sym);
                    ui.label(
                        RichText::new(&display)
                            .font(FontId::monospace(11.0))
                            .color(colors::PRIMARY),
                    );

                    // Status indicator
                    let (status_text, status_color) =
                        match self.rates_snapshot.get(sym) {
                            None => ("●", colors::GHOST),
                            Some(e) if e.price == 0.0 => ("●", colors::GHOST),
                            Some(e) if e.stale => ("●", colors::ERROR),
                            Some(_) => ("●", colors::GREEN),
                        };
                    ui.label(
                        RichText::new(status_text)
                            .font(FontId::monospace(9.0))
                            .color(status_color),
                    );
                });

                // Show last error if fetch failed
                if let Some(entry) = self.rates_snapshot.get(sym)
                    && entry.stale
                    && let Some(err) = &entry.last_error
                {
                    ui.label(
                        RichText::new(format!("  \u{21b3} {}", err))
                            .font(FontId::monospace(8.0))
                            .color(colors::ERROR),
                    );
                }
                ui.add_space(2.0);
            }
        }

        if let Some(idx) = remove_idx {
            let sym = self.pairs.remove(idx);
            self.positions.remove(&sym);
            self.shown.remove(&sym);
            *self.pairs_arc.lock().unwrap() = self.pairs.clone();
            self.rates.lock().unwrap().remove(&sym);
            self.config_dirty = true;
        }

        ui.add_space(4.0);

        // ── Refresh button + last-updated hint ────────────────────────────────
        ui.horizontal(|ui| {
            if ui
                .add(egui::Button::new(
                    RichText::new("Refresh Now")
                        .font(FontId::monospace(9.0))
                        .color(colors::PRIMARY),
                ))
                .clicked()
            {
                self.refresh_now.store(true, Ordering::Relaxed);
            }

            // Show age of most-recently updated pair
            let newest = self
                .rates_snapshot
                .values()
                .filter(|e| e.last_updated > 0)
                .map(|e| e.last_updated)
                .max();
            if let Some(ts) = newest {
                let age = rate::unix_now().saturating_sub(ts);
                let age_str = if age < 60 {
                    format!("{}s ago", age)
                } else {
                    format!("{}m ago", age / 60)
                };
                ui.label(
                    RichText::new(format!("updated {age_str}"))
                        .font(FontId::monospace(9.0))
                        .color(colors::GHOST),
                );
            }
        });

        ui.add_space(4.0);

        // ── Add pair input ────────────────────────────────────────────────────
        //
        //  [_____________] [Add]
        //  validating... / error message

        let is_validating = self.pending_validation.is_some();
        let can_add = !is_validating && !self.new_pair_input.trim().is_empty();
        let mut trigger_add = false;

        ui.horizontal(|ui| {
            let text_resp = ui.add_enabled(
                !is_validating,
                egui::TextEdit::singleline(&mut self.new_pair_input)
                    .hint_text("e.g. BTC-USD")
                    .desired_width(150.0)
                    .font(FontId::monospace(10.0)),
            );
            if text_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && can_add {
                trigger_add = true;
            }

            if ui
                .add_enabled(
                    can_add,
                    egui::Button::new(
                        RichText::new("Add").font(FontId::monospace(10.0)).color(
                            if can_add { colors::PRIMARY } else { colors::GHOST },
                        ),
                    )
                    .frame(true),
                )
                .clicked()
            {
                trigger_add = true;
            }
        });

        if trigger_add {
            let sym = self.new_pair_input.trim().to_uppercase();
            let (tx, rx) = std::sync::mpsc::channel();
            let sym_clone = sym.clone();
            std::thread::spawn(move || {
                let _ = tx.send(rate::validate_symbol(&sym_clone));
            });
            self.pending_validation = Some(PendingValidation { symbol: sym, rx });
            self.validation_error = None;
        }

        if is_validating {
            ui.label(
                RichText::new("validating\u{2026}")
                    .font(FontId::monospace(10.0))
                    .color(colors::GHOST),
            );
        }

        // Dismiss error after 3 seconds
        if let Some((msg, ts)) = &self.validation_error {
            if ts.elapsed().as_secs() < 3 {
                let msg = msg.clone();
                ui.label(
                    RichText::new(msg).font(FontId::monospace(10.0)).color(colors::ERROR),
                );
            } else {
                self.validation_error = None;
            }
        }
    }

    fn draw_converter_tab(&mut self, ui: &mut egui::Ui) {
        self.converter.draw(ui, &self.rates_snapshot);
    }

    fn draw_appearance_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Card BG  ").font(FontId::monospace(10.0)).color(colors::DIM),
            );
            let prev = self.opacity;
            ui.add(
                egui::Slider::new(&mut self.opacity, 0.0_f32..=1.0_f32)
                    .fixed_decimals(2)
                    .text(""),
            );
            if (self.opacity - prev).abs() > 0.001 {
                self.config_dirty = true;
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Text     ").font(FontId::monospace(10.0)).color(colors::DIM),
            );
            let prev = self.text_opacity;
            ui.add(
                egui::Slider::new(&mut self.text_opacity, 0.0_f32..=1.0_f32)
                    .fixed_decimals(2)
                    .text(""),
            );
            if (self.text_opacity - prev).abs() > 0.001 {
                self.config_dirty = true;
            }
        });
    }
}

// ── Windows DWM helper ────────────────────────────────────────────────────────

#[cfg(windows)]
impl HRateApp {
    /// Call DwmEnableBlurBehindWindow with DWM_BB_ENABLE + null region on every
    /// top-level window belonging to this process.  This overrides winit's call
    /// (DWM_BB_BLURREGION + empty rect) which prevents per-pixel alpha compositing
    /// on certain Windows configurations.
    fn apply_dwm_transparency() {
        use windows_sys::Win32::{
            Foundation::BOOL,
            Graphics::Dwm::{DwmEnableBlurBehindWindow, DWM_BB_ENABLE, DWM_BLURBEHIND},
            System::Threading::GetCurrentProcessId,
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId},
        };

        unsafe extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> BOOL {
            let target_pid = lparam as u32;
            let mut wpid: u32 = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut wpid) };
            if wpid == target_pid {
                let bb = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE,
                    fEnable: 1,
                    hRgnBlur: 0,
                    fTransitionOnMaximized: 0,
                };
                let _ = unsafe { DwmEnableBlurBehindWindow(hwnd, &bb) };
            }
            1
        }

        unsafe {
            let pid = GetCurrentProcessId();
            EnumWindows(Some(enum_cb), pid as isize);
        }
    }
}

// ── Thread shutdown on drop ───────────────────────────────────────────────────

impl Drop for HRateApp {
    fn drop(&mut self) {
        self.poller_stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.poller_handle.take() {
            let _ = handle.join();
        }
    }
}

// ── eframe::App ───────────────────────────────────────────────────────────────

impl eframe::App for HRateApp {
    /// Clear to fully transparent so per-pixel alpha blends against the desktop
    /// via the DWM compositor on Windows. Without this, the default opaque
    /// clear color prevents window transparency even when `with_transparent(true)`
    /// is set on the viewport.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        // Child immediate viewports use `visuals.panel_fill` as their clear colour,
        // so set it to TRANSPARENT. Every panel that needs a visible fill
        // supplies its own explicit Frame::fill(), so nothing breaks.
        ctx.style_mut(|s| s.visuals.panel_fill = egui::Color32::TRANSPARENT);

        // Refresh rates snapshot (non-blocking)
        if let Ok(map) = self.rates.try_lock() {
            self.rates_snapshot = map.clone();
        }

        // Poll pending symbol validation result
        if let Some(pending) = &self.pending_validation
            && let Ok(valid) = pending.rx.try_recv()
        {
            let sym = pending.symbol.clone();
            self.pending_validation = None;

            if valid {
                // Insert placeholder so the card shows loading immediately
                self.rates
                    .lock()
                    .unwrap()
                    .entry(sym.clone())
                    .or_insert_with(|| rate::RateEntry::placeholder(&sym));
                self.pairs.push(sym.clone());
                *self.pairs_arc.lock().unwrap() = self.pairs.clone();
                self.new_pair_input.clear();
                self.config_dirty = true;
                self.dwm_pending = self.dwm_pending.max(4);
            } else {
                self.validation_error = Some((
                    format!("'{}' not found on Yahoo Finance", sym),
                    Instant::now(),
                ));
            }
        }

        // Invisible 1×1 root host for child viewports
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::TRANSPARENT))
            .show(ctx, |_ui| {});

        // Poll system tray menu events
        while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            if ev.id.0 == self.quit_id {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if ev.id.0 == self.settings_id {
                self.show_settings = true;
            }
        }

        let n = self.pairs.len();
        let mut open_settings = false;
        let mut pos_updates: Vec<(String, egui::Pos2)> = Vec::new();

        // ── Rate card viewports ───────────────────────────────────────────────
        //
        //  Each pair is an independent OS window (immediate viewport).
        //  Positions are applied via with_position() on first render only;
        //  after that the OS manages the window and we just read the position.
        //
        //  ┌────────────────────────┐
        //  │ BTC/USD      +2.3%     │  ← display_name (DIM) + change% (GREEN/RED/GHOST)
        //  │ 67,340                 │  ← price (PRIMARY 20px)
        //  └────────────────────────┘

        for i in 0..n {
            let sym = self.pairs[i].clone();
            let _card = RateCard::new(&sym);

            let entry = self.rates_snapshot.get(&sym);
            let display_name = entry
                .map(|e| e.display_name.clone())
                .unwrap_or_else(|| rate::display_name_for_symbol(&sym));

            let (price_str, price_color, change_str, change_color) = entry
                .map(Self::card_display)
                .unwrap_or_else(|| {
                    (
                        "\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}".to_string(),
                        colors::GHOST,
                        "\u{00B7}\u{00B7}\u{00B7}".to_string(),
                        colors::GHOST,
                    )
                });

            let vp_id = egui::ViewportId::from_hash_of(&sym);
            let first_render = !self.shown.contains(&sym);
            if first_render {
                self.shown.insert(sym.clone());
            }

            let apply_pos = if first_render {
                Some(self.positions.get(&sym).copied().unwrap_or_else(|| {
                    let p = egui::pos2(60.0, 60.0 + i as f32 * (CARD_H + CARD_GAP));
                    self.positions.insert(sym.clone(), p);
                    self.config_dirty = true;
                    p
                }))
            } else {
                None
            };

            let mut vb = egui::ViewportBuilder::default()
                .with_title(display_name.as_str())
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_inner_size([CARD_W, CARD_H])
                .with_resizable(false)
                .with_taskbar(false);

            if let Some(pos) = apply_pos {
                vb = vb.with_position(pos);
            }

            let mut tracked_pos: Option<egui::Pos2> = None;
            let opacity = self.opacity;
            let text_opacity = self.text_opacity;

            ctx.show_viewport_immediate(vp_id, vb, |ctx, _class| {
                let (double_clicked, pos) = clock::draw_card_content(
                    ctx,
                    &display_name,
                    &price_str,
                    &change_str,
                    change_color,
                    price_color,
                    opacity,
                    text_opacity,
                );
                if double_clicked {
                    open_settings = true;
                }
                tracked_pos = pos;
            });

            if let Some(p) = tracked_pos {
                pos_updates.push((sym, p));
            }
        }

        // Apply position updates — persist config if anything moved
        for (sym, new_pos) in pos_updates {
            if self.positions.get(&sym) != Some(&new_pos) {
                self.positions.insert(sym, new_pos);
                self.config_dirty = true;
            }
        }

        if open_settings {
            self.show_settings = true;
        }

        if self.config_dirty {
            self.save_config();
        }

        if self.want_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // ── Windows DWM per-pixel alpha fix ───────────────────────────────────
        // winit calls DwmEnableBlurBehindWindow with DWM_BB_BLURREGION + a tiny
        // empty region, which prevents correct per-pixel alpha compositing on some
        // Windows configurations. We re-apply DWM_BB_ENABLE only (null region)
        // for a few frames after startup / new viewport creation to override it.
        #[cfg(windows)]
        if self.dwm_pending > 0 {
            Self::apply_dwm_transparency();
            self.dwm_pending -= 1;
        }

        // ── Settings viewport ─────────────────────────────────────────────────
        if self.show_settings {
            let mut close_settings = false;

            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("settings"),
                egui::ViewportBuilder::default()
                    .with_title("H-Rate — Settings")
                    .with_inner_size([340.0, 480.0])
                    .with_resizable(false)
                    .with_always_on_top()
                    .with_taskbar(false),
                |ctx, _class| {
                    if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                        close_settings = true;
                    }

                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::new()
                                .fill(colors::settings_bg())
                                .inner_margin(egui::Margin {
                                    left: 14,
                                    right: 14,
                                    top: 12,
                                    bottom: 12,
                                }),
                        )
                        .show(ctx, |ui| {
                            self.draw_settings_ui(ui);
                        });
                },
            );

            if close_settings {
                self.show_settings = false;
            }
        }
    }
}
