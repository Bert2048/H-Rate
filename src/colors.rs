use egui::Color32;

pub const PRIMARY: Color32 = Color32::from_rgb(255, 195, 95); // amber #FFC35F
pub const DIM: Color32 = Color32::from_rgb(122, 92, 42);      // #7A5C2A
pub const GHOST: Color32 = Color32::from_rgb(74, 56, 32);     // #4A3820
pub const GOLD: Color32 = Color32::from_rgb(255, 215, 0);     // #FFD700 (converter result)
pub const ERROR: Color32 = Color32::from_rgb(255, 85, 85);    // #FF5555
pub const GREEN: Color32 = Color32::from_rgb(85, 170, 85);    // #55AA55 (positive change%)
pub const RED: Color32 = Color32::from_rgb(170, 85, 85);      // #AA5555 (negative change%)

pub fn card_bg(opacity: f32) -> Color32 {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgba_unmultiplied(10, 8, 6, alpha)
}

pub fn settings_bg() -> Color32 {
    Color32::from_rgba_unmultiplied(12, 10, 7, 230)
}

/// Returns a color with reduced alpha — used for very-stale price text (offline + >24h cache).
pub fn extra_dim(base: Color32, opacity: f32) -> Color32 {
    let a = (opacity.clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a)
}
