//! Visual theme: light/dark palette (follows macOS), widget style and reusable components.
use crate::i18n::tr;
use std::sync::atomic::{AtomicUsize, Ordering};
use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Id, Margin, Modal, Rect, Response,
    RichText, Sense, Shadow, Stroke, TextStyle, Theme, Ui, Visuals,
};

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub input: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub purple: Color32,
    pub blue: Color32,
    pub teal: Color32,
    pub orange: Color32,
    /// old / backup files (.old.kdbx, "backup" in the name or in the folder)
    pub aged: Color32,
    pub shadow: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Selectable preset theme (the `id`s are kept as they were so saved preferences still work).
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    pub pal: Pal,
}

#[allow(clippy::too_many_arguments)]
const fn pal_of(
    bg: Color32, panel: Color32, card: Color32, input: Color32, border: Color32, hover: Color32, text: Color32, muted: Color32,
    accent: Color32, accent_soft: Color32, accent_text: Color32, ok: Color32, warn: Color32, danger: Color32, purple: Color32,
    blue: Color32, teal: Color32, orange: Color32, aged: Color32, shadow: u8,
) -> Pal {
    Pal { bg, panel, card, input, border, hover, text, muted, accent, accent_soft, accent_text, ok, warn, danger, purple, blue, teal, orange, aged, shadow }
}

// In light themes: no pure white, soft grey backgrounds and dark semantic colors (readable text on badges).
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "ardesia",
        name: "Slate",
        dark: false,
        pal: pal_of(
            rgb(225, 229, 235), rgb(214, 219, 227), rgb(236, 239, 243), rgb(245, 246, 248), rgb(196, 203, 214), rgb(207, 213, 223),
            rgb(27, 32, 42), rgb(84, 93, 108), rgb(64, 82, 206), rgb(210, 216, 245), rgb(46, 60, 170),
            rgb(20, 110, 54), rgb(134, 81, 6), rgb(179, 30, 44), rgb(100, 38, 200), rgb(28, 74, 196), rgb(13, 108, 101),
            rgb(169, 58, 12), rgb(128, 82, 26), 34,
        ),
    },
    Preset {
        id: "carta",
        name: "Paper",
        dark: false,
        pal: pal_of(
            rgb(232, 226, 215), rgb(222, 215, 202), rgb(241, 236, 227), rgb(248, 245, 238), rgb(205, 195, 178), rgb(218, 209, 194),
            rgb(42, 37, 31), rgb(102, 93, 80), rgb(14, 106, 100), rgb(200, 226, 221), rgb(10, 86, 81),
            rgb(36, 108, 44), rgb(127, 83, 8), rgb(170, 38, 38), rgb(112, 56, 160), rgb(32, 84, 160), rgb(14, 106, 100),
            rgb(156, 63, 15), rgb(130, 84, 30), 30,
        ),
    },
    Preset {
        id: "solarizzato",
        name: "Solarized",
        dark: false,
        pal: pal_of(
            rgb(238, 232, 213), rgb(228, 221, 199), rgb(250, 244, 226), rgb(253, 246, 227), rgb(212, 203, 178), rgb(224, 216, 192),
            rgb(7, 54, 66), rgb(81, 102, 108), rgb(30, 112, 175), rgb(207, 225, 235), rgb(22, 92, 148),
            rgb(84, 104, 0), rgb(129, 94, 0), rgb(188, 38, 36), rgb(87, 92, 166), rgb(27, 100, 155), rgb(19, 108, 102),
            rgb(168, 61, 17), rgb(129, 88, 35), 30,
        ),
    },
    Preset {
        id: "notte",
        name: "Night",
        dark: true,
        pal: pal_of(
            rgb(15, 17, 23), rgb(20, 23, 31), rgb(26, 30, 40), rgb(32, 37, 49), rgb(43, 49, 64), rgb(36, 41, 54),
            rgb(229, 232, 240), rgb(144, 150, 170), rgb(108, 124, 255), rgb(30, 34, 70), rgb(170, 180, 255),
            rgb(61, 214, 140), rgb(245, 185, 66), rgb(255, 107, 107), rgb(178, 148, 250), rgb(96, 165, 250), rgb(45, 212, 191),
            rgb(251, 146, 60), rgb(201, 162, 110), 140,
        ),
    },
    Preset {
        id: "grafite",
        name: "Graphite",
        dark: true,
        pal: pal_of(
            rgb(32, 33, 36), rgb(27, 28, 31), rgb(41, 43, 47), rgb(50, 52, 57), rgb(62, 65, 71), rgb(52, 55, 60),
            rgb(220, 222, 226), rgb(160, 164, 171), rgb(96, 158, 240), rgb(38, 55, 80), rgb(150, 192, 250),
            rgb(86, 196, 124), rgb(226, 178, 74), rgb(241, 132, 132), rgb(178, 152, 246), rgb(108, 170, 246), rgb(72, 196, 178),
            rgb(236, 150, 76), rgb(204, 166, 112), 120,
        ),
    },
    Preset {
        id: "nord",
        name: "Nord",
        dark: true,
        pal: pal_of(
            rgb(46, 52, 64), rgb(40, 45, 56), rgb(59, 66, 82), rgb(67, 76, 94), rgb(80, 90, 110), rgb(70, 79, 97),
            rgb(236, 239, 244), rgb(192, 199, 210), rgb(136, 192, 208), rgb(58, 82, 98), rgb(163, 212, 226),
            rgb(186, 205, 169), rgb(235, 203, 139), rgb(234, 186, 192), rgb(215, 192, 211), rgb(183, 201, 220), rgb(171, 204, 203),
            rgb(228, 190, 177), rgb(223, 193, 150), 110,
        ),
    },
    Preset {
        id: "contrasto",
        name: "High contrast",
        dark: true,
        pal: pal_of(
            rgb(0, 0, 0), rgb(10, 10, 10), rgb(18, 18, 18), rgb(30, 30, 30), rgb(130, 130, 130), rgb(48, 48, 48),
            rgb(255, 255, 255), rgb(205, 205, 205), rgb(255, 214, 0), rgb(72, 62, 0), rgb(255, 228, 90),
            rgb(0, 230, 118), rgb(255, 200, 0), rgb(255, 96, 96), rgb(214, 176, 255), rgb(120, 190, 255), rgb(0, 228, 216),
            rgb(255, 160, 64), rgb(236, 196, 128), 0,
        ),
    },
];

const AUTO_LIGHT: usize = 0; // Slate
const AUTO_DARK: usize = 3; // Night
const SETTINGS: &str = "aspetto.json";

/// Current choice: usize::MAX = automatic (follows macOS).
static CHOICE: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn choice() -> Option<usize> {
    let c = CHOICE.load(Ordering::Relaxed);
    (c < PRESETS.len()).then_some(c)
}

pub fn active(ctx: &egui::Context) -> &'static Preset {
    match choice() {
        Some(i) => &PRESETS[i],
        None => &PRESETS[if ctx.theme() == Theme::Dark { AUTO_DARK } else { AUTO_LIGHT }],
    }
}

pub fn pal(ctx: &egui::Context) -> Pal {
    active(ctx).pal
}

/// Soft color for the background of badges and banners.
pub fn soft(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Readable text on a solid background of color `c` (black or white depending on luminance).
pub fn on(c: Color32) -> Color32 {
    let l = 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
    if l > 150.0 { rgb(20, 22, 28) } else { Color32::WHITE }
}

fn visuals(p: Pal, dark: bool) -> Visuals {
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.extreme_bg_color = p.input;
    v.faint_bg_color = mix(p.card, p.bg, 0.5);
    v.code_bg_color = p.input;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(p.shadow) };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(p.shadow / 2) };
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = r;
        s.expansion = 0.0;
    }
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.bg_fill = p.input;
    w.inactive.weak_bg_fill = p.input;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, soft(p.accent, 170));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.5_f32, p.text);
    w.open = w.active;
    v
}

/// Applies a theme (None = automatic); `persist` saves it to aspetto.json (only when the user chooses).
pub fn apply(ctx: &egui::Context, idx: Option<usize>, persist: bool) {
    CHOICE.store(idx.unwrap_or(usize::MAX), Ordering::Relaxed);
    match idx {
        Some(i) => {
            let p = &PRESETS[i];
            let t = if p.dark { Theme::Dark } else { Theme::Light };
            ctx.set_visuals_of(t, visuals(p.pal, p.dark));
            ctx.set_theme(t);
        }
        None => {
            ctx.set_visuals_of(Theme::Light, visuals(PRESETS[AUTO_LIGHT].pal, false));
            ctx.set_visuals_of(Theme::Dark, visuals(PRESETS[AUTO_DARK].pal, true));
            ctx.set_theme(egui::ThemePreference::System);
        }
    }
    if !persist {
        return;
    }
    let id = idx.map(|i| PRESETS[i].id).unwrap_or("auto");
    let _ = crate::config::write_private(&crate::config::file(SETTINGS), format!("{{\"preset\": \"{id}\"}}").as_bytes());
}

fn saved_choice() -> Option<usize> {
    let b = std::fs::read(crate::config::file(SETTINGS)).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&b).ok()?;
    let id = v.get("preset")?.as_str()?;
    PRESETS.iter().position(|p| p.id == id)
}

pub fn install(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.window_margin = Margin::same(22);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.scroll.bar_width = 8.0;
        s.text_styles = [
            (TextStyle::Small, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(22.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
        ]
        .into();
    });
    apply(ctx, saved_choice(), false);
}

/// Theme picker menu, with a color preview.
pub fn preset_menu(ui: &mut Ui, ctx: &egui::Context) {
    ui.set_min_width(230.0);
    let cur = choice();
    let row = |ui: &mut Ui, name: &str, sw: [Color32; 4], selected: bool| -> bool {
        let p = pal(ui.ctx());
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
        let painter = ui.painter();
        if selected || resp.hovered() {
            painter.rect_filled(rect, CornerRadius::same(6), if selected { p.accent_soft } else { p.hover });
        }
        // preview: background, card, accent, text
        let base = rect.left_center() + egui::vec2(10.0, 0.0);
        let r = Rect::from_min_size(base - egui::vec2(0.0, 9.0), egui::vec2(46.0, 18.0));
        painter.rect_filled(r, CornerRadius::same(5), sw[0]);
        painter.rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        painter.rect_filled(Rect::from_min_size(r.min + egui::vec2(4.0, 4.0), egui::vec2(18.0, 10.0)), CornerRadius::same(3), sw[1]);
        painter.circle_filled(r.min + egui::vec2(30.0, 9.0), 4.0, sw[2]);
        painter.circle_filled(r.min + egui::vec2(39.0, 9.0), 4.0, sw[3]);
        painter.text(base + egui::vec2(58.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), if selected { p.accent_text } else { p.text });
        if selected {
            painter.text(rect.right_center() - egui::vec2(10.0, 0.0), Align2::RIGHT_CENTER, "✔", FontId::proportional(13.0), p.accent_text);
        }
        resp.clicked()
    };
    let (l, d) = (&PRESETS[AUTO_LIGHT].pal, &PRESETS[AUTO_DARK].pal);
    if row(ui, tr("Auto (follows macOS)"), [l.bg, d.bg, l.accent, d.accent], cur.is_none()) {
        apply(ctx, None, true);
        ui.close_menu();
    }
    ui.separator();
    for (i, pr) in PRESETS.iter().enumerate() {
        if i == AUTO_DARK {
            ui.separator();
        }
        let q = &pr.pal;
        if row(ui, tr(pr.name), [q.bg, q.card, q.accent, q.text], cur == Some(i)) {
            apply(ctx, Some(i), true);
            ui.close_menu();
        }
    }
}

// ---------- components ----------

pub fn card(p: Pal) -> Frame {
    Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

pub fn btn(text: impl Into<String>) -> Button<'static> {
    Button::new(text.into()).min_size(egui::vec2(0.0, 30.0))
}

pub fn primary(p: Pal, text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text.into()).color(on(p.accent)).strong())
        .fill(p.accent)
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(0.0, 30.0))
}

pub fn danger(p: Pal, text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text.into()).color(on(p.danger)).strong())
        .fill(p.danger)
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(0.0, 30.0))
}

pub fn danger_outline(p: Pal, text: impl Into<String>) -> Button<'static> {
    Button::new(RichText::new(text.into()).color(p.danger))
        .fill(soft(p.danger, 18))
        .stroke(Stroke::new(1.0_f32, soft(p.danger, 110)))
        .min_size(egui::vec2(0.0, 30.0))
}

pub fn pill(ui: &mut Ui, text: impl Into<String>, fg: Color32) -> Response {
    Frame::NONE
        .fill(soft(fg, 30))
        .stroke(Stroke::new(1.0_f32, soft(fg, 70)))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| ui.label(RichText::new(text.into()).size(11.5).color(fg)))
        .response
}

pub fn chip(ui: &mut Ui, p: Pal, label: &str, count: usize, selected: bool) -> Response {
    let (fg, bg, st) = if selected { (p.accent_text, p.accent_soft, soft(p.accent, 90)) } else { (p.muted, p.card, p.card) };
    let text = RichText::new(format!("{label}   {count}")).color(fg).size(12.5);
    ui.add(Button::new(text).fill(bg).stroke(Stroke::new(1.0_f32, st)).corner_radius(CornerRadius::same(15)).min_size(egui::vec2(0.0, 28.0)))
        .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn nav_item(ui: &mut Ui, p: Pal, icon: &str, label: &str, selected: bool, badge: Option<usize>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::click());
    let painter = ui.painter();
    if selected || resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), if selected { p.accent_soft } else { p.hover });
    }
    if selected {
        let bar = Rect::from_min_size(rect.left_top() + egui::vec2(0.0, 6.0), egui::vec2(3.0, 18.0));
        painter.rect_filled(bar, CornerRadius::same(2), p.accent);
    }
    let fg = if selected { p.accent_text } else { p.text };
    let ir = Rect::from_center_size(rect.left_center() + egui::vec2(21.0, 0.0), egui::vec2(17.0, 17.0));
    if !crate::icons::paint(painter, icon, ir) {
        painter.text(rect.left_center() + egui::vec2(14.0, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(15.0), fg);
    }
    // the badge is drawn first: the label gets only the space left of it
    let mut right = rect.right() - 6.0;
    if let Some(n) = badge.filter(|n| *n > 0) {
        let g = painter.layout_no_wrap(n.to_string(), FontId::proportional(11.0), if selected { p.accent_text } else { p.muted });
        let w = g.size().x + 14.0;
        let r = Rect::from_center_size(rect.right_center() - egui::vec2(10.0 + w / 2.0, 0.0), egui::vec2(w, 18.0));
        painter.rect_filled(r, CornerRadius::same(9), if selected { soft(p.accent, 50) } else { p.hover });
        painter.galley(r.center() - g.size() / 2.0, g, p.muted);
        right = r.left() - 6.0;
    }
    let left = rect.left() + 40.0;
    let (g, cut) = one_line(ui, label, FontId::proportional(13.5), fg, right - left);
    painter.galley(egui::pos2(left, rect.center().y - g.size().y / 2.0), g, fg);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if cut { resp.on_hover_text(label) } else { resp }
}

/// Text on one line, cut with "…" if wider than `max_w`. Returns the galley and whether it was cut.
fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> (std::sync::Arc<egui::Galley>, bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let g = ui.fonts(|f| f.layout_job(job));
    let cut = g.elided;
    (g, cut)
}

/// Tree triangle: ▸ closed, ▾ open.
pub fn paint_chevron(painter: &egui::Painter, c: egui::Pos2, open: bool, color: Color32) {
    let s = 4.0;
    let pts = if open {
        vec![c + egui::vec2(-s, -s * 0.55), c + egui::vec2(s, -s * 0.55), c + egui::vec2(0.0, s * 0.75)]
    } else {
        vec![c + egui::vec2(-s * 0.55, -s), c + egui::vec2(-s * 0.55, s), c + egui::vec2(s * 0.75, 0.0)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Triangle button to open/close a node.
pub fn chevron(ui: &mut Ui, p: Pal, open: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(5), p.hover);
    }
    paint_chevron(ui.painter(), rect.center(), open, if resp.hovered() { p.text } else { p.muted });
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if open { tr("Collapse") } else { tr("Expand") })
}

/// Wallet tree item in the sidebar. `chevron`: Some(open) if the node has children.
/// Returns the response and true if the triangle (open/close) was pressed instead of the item.
pub fn tree_item(ui: &mut Ui, p: Pal, label: &str, depth: usize, selected: bool, count: usize, chevron: Option<bool>) -> (Response, bool) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 27.0), Sense::click());
    let painter = ui.painter();
    if selected || resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(7), if selected { p.accent_soft } else { p.hover });
    }
    let fg = if selected { p.accent_text } else if depth == 0 { p.text } else { p.muted };
    let x = rect.left() + 8.0 + depth as f32 * 14.0;
    let chev = Rect::from_min_max(egui::pos2(rect.left(), rect.top()), egui::pos2(x + 18.0, rect.bottom()));
    if let Some(open) = chevron {
        let hot = resp.hovered() && resp.hover_pos().is_some_and(|q| chev.contains(q));
        paint_chevron(painter, egui::pos2(x + 8.0, rect.center().y), open, if hot { p.text } else { p.muted });
    }
    let (g, cut) = one_line(ui, label, FontId::proportional(12.5), fg, rect.right() - (x + 20.0) - if count > 0 { 34.0 } else { 8.0 });
    painter.galley(egui::pos2(x + 20.0, rect.center().y - g.size().y / 2.0), g, fg);
    let resp = if cut { resp.on_hover_text(label) } else { resp };
    if count > 0 {
        painter.text(rect.right_center() - egui::vec2(10.0, 0.0), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(11.0), p.muted);
    }
    let toggled = chevron.is_some() && resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| chev.contains(q));
    (resp.on_hover_cursor(CursorIcon::PointingHand), toggled)
}

/// Colored banner (outcomes, warnings).
pub fn banner(ui: &mut Ui, fg: Color32, icon: &str, text: &str) {
    Frame::NONE
        .fill(soft(fg, 26))
        .stroke(Stroke::new(1.0_f32, soft(fg, 90)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon).color(fg).size(15.0));
                ui.label(RichText::new(text).color(fg));
            });
        });
}

pub fn page_header(ui: &mut Ui, p: Pal, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(24.0).strong().color(p.text));
    ui.label(RichText::new(subtitle).color(p.muted));
}

pub fn section(ui: &mut Ui, p: Pal, title: &str) {
    ui.label(RichText::new(title.to_uppercase()).size(11.0).strong().color(p.muted));
    ui.add_space(2.0);
}

/// List row: icon, title, subtitle and a button on the right. Returns true if pressed.
pub fn list_row(ui: &mut Ui, p: Pal, icon: &str, title: &str, sub: &str, action: &str) -> bool {
    let mut clicked = false;
    Frame::NONE.inner_margin(Margin::symmetric(6, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(18.0));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong());
                ui.label(RichText::new(sub).color(p.muted).size(12.0));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = ui.add(btn(action)).clicked();
            });
        });
    });
    clicked
}

pub fn empty_state(ui: &mut Ui, p: Pal, icon: &str, title: &str, sub: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        ui.label(RichText::new(icon).size(40.0));
        ui.add_space(6.0);
        ui.label(RichText::new(title).size(16.0).strong());
        ui.label(RichText::new(sub).color(p.muted));
        ui.add_space(48.0);
    });
}

/// Centered modal window with a dimmed background.
pub fn modal<R>(ctx: &egui::Context, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ctx);
    let frame = Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(24))
        .shadow(Shadow { offset: [0, 16], blur: 48, spread: 0, color: Color32::from_black_alpha(p.shadow) });
    Modal::new(Id::new(("modal", title)))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(if ctx.theme() == Theme::Dark { 150 } else { 90 }))
        .show(ctx, |ui| {
            ui.set_min_width(400.0);
            ui.label(RichText::new(title).size(18.0).strong());
            ui.add_space(10.0);
            add(ui)
        })
        .inner
}

/// Draggable strip to move the window (the title bar is hidden).
pub fn drag_strip(ui: &mut Ui, h: f32) {
    let (_, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click_and_drag());
    if r.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if r.double_clicked() {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
}

