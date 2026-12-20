//! Color icons (Noto Emoji, SIL OFL 1.1, see assets/icons) and the app icon, as egui textures.
//! egui draws emoji from its fonts in a single color: these images are used where the color matters.
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::Mutex;

/// Emoji → embedded PNG.
fn png(icon: &str) -> Option<&'static [u8]> {
    Some(match icon.trim_end_matches('\u{fe0f}') {
        "📂" => include_bytes!("../assets/icons/1f4c2.png"),
        "✨" => include_bytes!("../assets/icons/2728.png"),
        "🚫" => include_bytes!("../assets/icons/1f6ab.png"),
        "🗑" => include_bytes!("../assets/icons/1f5d1.png"),
        "🔍" => include_bytes!("../assets/icons/1f50d.png"),
        "🧹" => include_bytes!("../assets/icons/1f9f9.png"),
        "🏢" => include_bytes!("../assets/icons/1f3e2.png"),
        "🛡" => include_bytes!("../assets/icons/1f6e1.png"),
        "🔑" => include_bytes!("../assets/icons/1f511.png"),
        "🔓" => include_bytes!("../assets/icons/1f513.png"),
        "🔒" => include_bytes!("../assets/icons/1f512.png"),
        "app" => include_bytes!("../../AppIcon.png"),
        _ => return None,
    })
}

static CACHE: Mutex<Option<HashMap<String, Option<TextureHandle>>>> = Mutex::new(None);

/// Texture of the icon (loaded once). None if there is no image for it.
pub fn texture(ctx: &egui::Context, icon: &str) -> Option<TextureHandle> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = c.get_or_insert_with(HashMap::new);
    if let Some(t) = map.get(icon) {
        return t.clone();
    }
    let t = png(icon).and_then(|b| image::load_from_memory_with_format(b, image::ImageFormat::Png).ok()).map(|img| {
        // the app icon is 1024 px: shrink it once, with a good filter
        let img = if img.width() > 128 { img.resize(128, 128, image::imageops::FilterType::Lanczos3) } else { img };
        let rgba = img.into_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        ctx.load_texture(format!("icon-{icon}"), ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), TextureOptions::LINEAR)
    });
    map.insert(icon.to_string(), t.clone());
    t
}

/// Draws the icon in `rect`. Returns false if there is no image for it (the caller then draws the glyph).
pub fn paint(painter: &egui::Painter, icon: &str, rect: Rect) -> bool {
    match texture(painter.ctx(), icon) {
        Some(t) => {
            painter.image(t.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            true
        }
        None => false,
    }
}

/// Icon as a widget of side `size` (falls back to the glyph).
pub fn show(ui: &mut egui::Ui, icon: &str, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    if !paint(ui.painter(), icon, rect) {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(size * 0.9), ui.visuals().text_color());
    }
    resp
}
