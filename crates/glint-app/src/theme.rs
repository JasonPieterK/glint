//! Tokens from docs/design.md, the egui style and the shared widgets of all Glint windows.
use crate::icons::{self, Icon};
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, TextStyle, Theme, Ui, Vec2,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub hover: Color32,
    /// Border of a control and mark of "off": 3:1 on `bg` and on `surface`.
    pub off: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    /// Yellow that stays readable as text or a thin line on `bg`.
    pub accent_text: Color32,
    pub red: Color32,
    pub green: Color32,
    /// The part of a progress bar that is not done. The sweep has 3:1 on it.
    pub track: Color32,
    /// Gradients, first color at the top or left. See `gradient`.
    pub surface: Stops,
    pub primary: Stops,
    pub primary_hover: Stops,
    pub primary_press: Stops,
    /// Band at the top of the consent page.
    pub header: Stops,
}

pub type Stops = [Color32; 2];

const PRIMARY: Stops = [hex(0xffd23f), hex(0xffb020)];
const PRIMARY_HOVER: Stops = [hex(0xffe07a), hex(0xffc24d)];
const PRIMARY_PRESS: Stops = [hex(0xf0bd1f), hex(0xe89a0c)];

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Palette {
    pub const DARK: Self = Self {
        bg: hex(0x191919),
        text: hex(0xe8e8e8),
        muted: hex(0x979797),
        line: hex(0x373737),
        hover: hex(0x2f2f2f),
        off: hex(0x7d7d7d),
        accent: hex(0xffd23f),
        on_accent: hex(0x111111),
        accent_text: hex(0xffd23f),
        red: hex(0xff7369),
        green: hex(0x4dab9a),
        track: hex(0x373737),
        surface: [hex(0x262626), hex(0x171717)],
        primary: PRIMARY,
        primary_hover: PRIMARY_HOVER,
        primary_press: PRIMARY_PRESS,
        header: [hex(0x453608), hex(0x1c1b18)],
    };
    pub const LIGHT: Self = Self {
        bg: hex(0xffffff),
        text: hex(0x37352f),
        muted: hex(0x696967),
        line: hex(0xe9e9e7),
        hover: hex(0xf1f1ef),
        off: hex(0x827f77),
        accent: hex(0xffd23f),
        on_accent: hex(0x111111),
        accent_text: hex(0x855b03),
        red: hex(0xb3261e),
        green: hex(0x1d6b4a),
        track: hex(0x37352f),
        surface: [hex(0xffffff), hex(0xf1f0ec)],
        primary: PRIMARY,
        primary_hover: PRIMARY_HOVER,
        primary_press: PRIMARY_PRESS,
        header: [hex(0xffdf7a), hex(0xfff8e1)],
    };

    /// The palette of the Windows app theme. Windows high contrast takes system colors.
    pub fn of(ctx: &egui::Context) -> Self {
        if crate::sys::high_contrast() {
            return Self::high_contrast();
        }
        match ctx.theme() {
            Theme::Dark => Self::DARK,
            Theme::Light => Self::LIGHT,
        }
    }

    fn high_contrast() -> Self {
        let c = |i| {
            let v = crate::sys::sys_color(i);
            Color32::from_rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8)
        };
        let (window, text, hi, hi_text) = (c(5), c(8), c(13), c(14));
        Self {
            bg: window,
            text,
            muted: text,
            line: text,
            hover: window,
            off: text,
            accent: hi,
            on_accent: hi_text,
            accent_text: hi,
            red: text,
            green: text,
            track: window,
            surface: [window; 2],
            primary: [hi; 2],
            primary_hover: [hi; 2],
            primary_press: [hi; 2],
            header: [window; 2],
        }
    }
}

pub fn reduce_motion() -> bool {
    !crate::sys::animations_on()
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Segoe UI with CJK fallbacks, plus the style of both themes. Call once per egui context.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut load = |key: &str, file: &str| {
        let bytes = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")).ok()?;
        fonts
            .font_data
            .insert(key.into(), Arc::new(FontData::from_owned(bytes)));
        Some(key.to_string())
    };
    let regular = load("win", "segoeui.ttf");
    let bold = load("win_semibold", "seguisb.ttf");
    let cjk: Vec<String> = [
        ("win_ko", "malgun.ttf"),
        ("win_hans", "msyh.ttc"),
        ("win_hant", "msjh.ttc"),
    ]
    .into_iter()
    .filter_map(|(k, f)| load(k, f))
    .collect();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let chain = |first: &Option<String>| {
        first
            .iter()
            .chain(&cjk)
            .chain(&fallback)
            .cloned()
            .collect::<Vec<_>>()
    };
    let (prop, semi) = (
        chain(&regular),
        chain(if bold.is_some() { &bold } else { &regular }),
    );
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(fonts);

    for theme in [Theme::Dark, Theme::Light] {
        let p = match (crate::sys::high_contrast(), theme) {
            (true, _) => Palette::high_contrast(),
            (false, Theme::Dark) => Palette::DARK,
            (false, Theme::Light) => Palette::LIGHT,
        };
        ctx.style_mut_of(theme, |s| style(s, p, theme));
    }
}

fn style(s: &mut egui::Style, p: Palette, theme: Theme) {
    let mut v = if theme == Theme::Dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.extreme_bg_color = p.bg;
    v.text_edit_bg_color = Some(p.bg);
    v.faint_bg_color = p.hover;
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.accent_text;
    v.error_fg_color = p.red;
    v.weak_text_color = Some(p.muted);
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(10);
    v.window_shadow = egui::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    v.popup_shadow = v.window_shadow;
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(2.0, p.accent_text); // focused text field
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.bg;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (st, fill, edge) in [
        (&mut w.inactive, p.bg, p.off),
        (&mut w.hovered, p.hover, p.muted),
        (&mut w.active, p.hover, p.accent_text),
        (&mut w.open, p.hover, p.muted),
    ] {
        st.bg_fill = fill;
        st.weak_bg_fill = fill;
        st.fg_stroke = Stroke::new(1.0, p.text);
        st.bg_stroke = Stroke::new(1.0, edge);
        st.corner_radius = CornerRadius::same(6);
        st.expansion = 0.0;
    }
    // a focused widget draws as active: this is the focus ring of the egui widgets
    w.active.bg_stroke = Stroke::new(2.0, p.accent_text);
    // the slider rail must show on the page
    w.inactive.bg_fill = p.off;
    s.visuals = v;
    s.text_styles = [
        (TextStyle::Heading, semibold(18.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    s.spacing.item_spacing = egui::vec2(8.0, 8.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size.y = 36.0;
    s.spacing.text_edit_width = 280.0;
    s.interaction.selectable_labels = false;
}

/// Rounded rect with a gradient from top to bottom, or from left to right with `across`.
/// The colors are the two pixels of a texture: the graphics card blends them, so there are no
/// steps, and egui smooths the corners as for each other rect.
pub fn gradient(
    ctx: &egui::Context,
    rect: Rect,
    radius: f32,
    stops: Stops,
    across: bool,
) -> egui::Shape {
    let shape = egui::epaint::RectShape::filled(rect, radius, stops[0]);
    if stops[0] == stops[1] {
        return shape.into();
    }
    let id = egui::Id::unique(("glint-gradient", stops, across));
    let cached = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id));
    let texture = cached.unwrap_or_else(|| {
        let size = if across { [2, 1] } else { [1, 2] };
        let image = egui::ColorImage::new(size, stops.to_vec());
        let t = ctx.load_texture("gradient", image, egui::TextureOptions::LINEAR);
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    // from the center of one pixel to the center of the other
    let (from, to) = if across {
        (Pos2::new(0.25, 0.5), Pos2::new(0.75, 0.5))
    } else {
        (Pos2::new(0.5, 0.25), Pos2::new(0.5, 0.75))
    };
    egui::epaint::RectShape::filled(rect, radius, Color32::WHITE)
        .with_texture(texture.id(), Rect::from_min_max(from, to))
        .into()
}

/// The yellow of a main button, for its state.
fn primary(p: &Palette, r: &Response) -> Stops {
    if r.is_pointer_button_down_on() {
        p.primary_press
    } else if r.hovered() {
        p.primary_hover
    } else {
        p.primary
    }
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: f32) {
    if r.has_focus() {
        let p = Palette::of(ui.ctx());
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, p.accent_text),
            StrokeKind::Outside,
        );
    }
}

fn info(r: &Response, kind: egui::Role, on: bool, label: &str) {
    r.widget_info(|| egui::WidgetInfo::selected(kind, true, on, label));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Secondary,
    /// Deletes something.
    Danger,
}

const ICON: f32 = 18.0;

/// `rect` at the press scale: down to 0.97 and back. A quick second press bends the path.
fn pressed(ctx: &egui::Context, r: &Response, rect: Rect) -> Rect {
    let down = r.is_pointer_button_down_on() && !reduce_motion();
    let t = glide(ctx, r.id.with("press"), if down { 100.0 } else { 0.0 });
    Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.0003 * t))
}

pub fn button_width(ui: &Ui, text: &str) -> f32 {
    let t = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(14.0), Color32::WHITE)
        .size()
        .x;
    t + ICON + 8.0 + 24.0
}

/// 36 px button with an icon, drawn in `rect`.
pub fn button_at(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    text: &str,
    kind: Kind,
) -> Response {
    let sense = if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(rect, id, sense);
    info(&r, egui::Role::Button, false, text);
    let p = Palette::of(ui.ctx());
    let body = pressed(ui.ctx(), &r, rect);
    let flat = if r.hovered() { p.hover } else { p.bg };
    let (fill, fg, edge) = if !ui.is_enabled() {
        ([p.bg; 2], p.off, p.line)
    } else {
        match kind {
            // yellow alone has no edge on a light page
            Kind::Primary => (primary(&p, &r), p.on_accent, p.accent_text),
            Kind::Secondary => ([flat; 2], p.text, p.off),
            Kind::Danger => ([flat; 2], p.red, p.red),
        }
    };
    ui.painter().add(gradient(ui.ctx(), body, 6.0, fill, false));
    ui.painter()
        .rect_stroke(body, 6.0, Stroke::new(1.0, edge), StrokeKind::Inside);
    focus_ring(ui, &r, body, 6.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(14.0), fg);
    let x = body.center().x - (ICON + 8.0 + galley.size().x) / 2.0;
    let at = Rect::from_min_size(
        Pos2::new(x, body.center().y - ICON / 2.0),
        Vec2::splat(ICON),
    );
    icons::image(ui.ctx(), icon, ICON, fg).paint_at(ui, at);
    ui.painter().galley(
        Pos2::new(x + ICON + 8.0, body.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    r
}

/// Button in the layout flow.
pub fn button(ui: &mut Ui, icon: Icon, text: &str, kind: Kind) -> Response {
    let (rect, slot) =
        ui.allocate_exact_size(Vec2::new(button_width(ui, text), 36.0), Sense::hover());
    button_at(ui, rect, slot.id.with("button"), icon, text, kind)
}

/// Round icon-only button with a tooltip. `on` fills it yellow.
pub fn icon_button_at(
    ui: &mut Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    tip: &str,
    on: bool,
) -> Response {
    let r = ui.interact(rect, id, Sense::click());
    info(&r, egui::Role::Button, on, tip);
    let p = Palette::of(ui.ctx());
    let radius = rect.height() / 2.0;
    let body = pressed(ui.ctx(), &r, rect);
    if on {
        let fill = primary(&p, &r);
        ui.painter()
            .add(gradient(ui.ctx(), body, radius, fill, false));
        let edge = Stroke::new(1.0, p.accent_text);
        ui.painter()
            .rect_stroke(body, radius, edge, StrokeKind::Inside);
    } else if r.hovered() {
        ui.painter().rect_filled(body, radius, p.hover);
    }
    focus_ring(ui, &r, body, radius);
    let color = if on { p.on_accent } else { p.text };
    icons::image(ui.ctx(), icon, ICON, color)
        .paint_at(ui, Rect::from_center_size(body.center(), Vec2::splat(ICON)));
    r.on_hover_text(tip)
}

/// Eases `target` toward its last value: the sliding marker and thumbs.
pub fn glide(ctx: &egui::Context, id: egui::Id, target: f32) -> f32 {
    let mut v = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(target);
    v += (target - v) * (1.0 - (-ctx.input(|i| i.stable_dt).min(0.05) * 20.0).exp());
    if (target - v).abs() < 0.5 || reduce_motion() {
        v = target;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, v));
    v
}

/// A thin bar in `rect`. `done` is a known share; None sweeps, or rests with reduced motion.
pub fn progress_bar(
    painter: &egui::Painter,
    rect: Rect,
    done: Option<f32>,
    time: f64,
    p: &Palette,
) {
    painter.rect_filled(rect, 2.0, p.track);
    let (from, to) = match done {
        Some(f) => (0.0, f.clamp(0.0, 1.0)),
        None if reduce_motion() => (0.35, 0.65),
        None => {
            let t = (time / 1.4).fract() as f32 * 1.3 - 0.3;
            (t.max(0.0), (t + 0.3).min(1.0))
        }
    };
    let part = Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * from, rect.top()),
        Pos2::new(rect.left() + rect.width() * to, rect.bottom()),
    );
    painter.add(gradient(painter.ctx(), part, 2.0, p.primary, true));
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(40.0, 36.0), Sense::hover());
    let track = Rect::from_center_size(rect.center(), Vec2::new(40.0, 22.0));
    let sense = if ui.is_enabled() {
        Sense::click()
    } else {
        Sense::hover()
    };
    // the whole 36 pt row takes the click, not only the track
    let mut r = ui.interact(rect, ui.scope_id().with(("toggle", label)), sense);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    info(&r, egui::Role::CheckBox, *on, label);
    let p = Palette::of(ui.ctx());
    // from side to side, in points
    let way = track.width() - 22.0;
    let x = glide(ui.ctx(), r.id, if *on { way } else { 0.0 });
    let t = x / way;
    let fill = p.off.lerp_to_gamma(p.accent, t);
    ui.painter()
        .rect_filled(track, 11.0, if ui.is_enabled() { fill } else { p.line });
    if *on && ui.is_enabled() {
        let edge = Stroke::new(1.0, p.accent_text);
        ui.painter()
            .rect_stroke(track, 11.0, edge, StrokeKind::Inside);
    }
    ui.painter().circle_filled(
        Pos2::new(track.left() + 11.0 + x, track.center().y),
        8.0,
        Color32::WHITE.lerp_to_gamma(p.on_accent, t),
    );
    focus_ring(ui, &r, track, 11.0);
    r
}

/// Segmented control for 2 to 4 choices.
pub fn segmented(ui: &mut Ui, salt: &str, labels: &[String], selected: &mut usize) {
    let p = Palette::of(ui.ctx());
    let font = FontId::proportional(14.0);
    let widest = labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.clone(), font.clone(), p.text)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let seg = widest + 24.0;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(seg * labels.len() as f32 + 6.0, 36.0),
        Sense::hover(),
    );
    ui.painter().rect_filled(rect, 6.0, p.hover);
    let id = ui.scope_id().with(salt);
    let x = glide(ui.ctx(), id, seg * *selected as f32);
    let thumb = Rect::from_min_size(rect.min + Vec2::new(3.0 + x, 3.0), Vec2::new(seg, 30.0));
    ui.painter().rect_filled(thumb, 4.0, p.bg);
    ui.painter()
        .rect_stroke(thumb, 4.0, Stroke::new(1.0, p.off), StrokeKind::Inside);
    for (i, label) in labels.iter().enumerate() {
        let br = Rect::from_min_size(
            rect.min + Vec2::new(3.0 + seg * i as f32, 3.0),
            Vec2::new(seg, 30.0),
        );
        let r = ui.interact(br, id.with(i), Sense::click());
        if r.clicked() {
            *selected = i;
        }
        info(&r, egui::Role::RadioButton, *selected == i, label);
        let color = if *selected == i || r.hovered() {
            p.text
        } else {
            p.muted
        };
        ui.painter().text(
            br.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font.clone(),
            color,
        );
        focus_ring(ui, &r, br, 4.0);
    }
}

pub struct Choice {
    pub label: &'static str,
    pub icon: Icon,
    /// The icon keeps its own colors. Else it takes the text color.
    pub colored: bool,
}

fn choice_content(ui: &Ui, rect: Rect, c: &Choice) {
    let p = Palette::of(ui.ctx());
    let at = Rect::from_center_size(
        Pos2::new(rect.left() + 12.0 + ICON / 2.0, rect.center().y),
        Vec2::splat(ICON),
    );
    let tint = if c.colored { Color32::WHITE } else { p.text };
    icons::image(ui.ctx(), c.icon, ICON, tint).paint_at(ui, at);
    ui.painter().text(
        Pos2::new(at.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        c.label,
        FontId::proportional(14.0),
        p.text,
    );
}

/// 36 px dropdown with a logo per row. Keys: arrows, Home, End, Enter, Esc.
pub fn dropdown(ui: &mut Ui, name: &str, choices: &[Choice], selected: &mut usize) {
    const WIDTH: f32 = 280.0;
    let p = Palette::of(ui.ctx());
    let (rect, button) = ui.allocate_exact_size(Vec2::new(WIDTH, 36.0), Sense::click());
    let current = &choices[*selected];
    button.widget_info(|| {
        let mut w = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name);
        w.current_text_value = Some(current.label.to_string());
        w
    });
    let fill = if button.hovered() { p.hover } else { p.bg };
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter()
        .rect_stroke(rect, 6.0, Stroke::new(1.0, p.off), StrokeKind::Inside);
    focus_ring(ui, &button, rect, 6.0);
    choice_content(ui, rect, current);
    let c = Pos2::new(rect.right() - 18.0, rect.center().y);
    ui.painter().line(
        vec![
            c + Vec2::new(-4.0, -2.0),
            c + Vec2::new(0.0, 2.0),
            c + Vec2::new(4.0, -2.0),
        ],
        Stroke::new(1.5, p.muted),
    );

    let popup = egui::Popup::default_response_id(&button);
    let was_open = egui::Popup::is_id_open(ui.ctx(), popup);
    let arrows = !was_open
        && button.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp));
    if button.has_focus() {
        // the arrows open the list, so egui must not move the focus with them
        let filter = egui::EventFilter {
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(button.id, filter));
    }
    let set = if arrows {
        Some(egui::SetOpenCommand::Bool(true))
    } else {
        button.clicked().then_some(egui::SetOpenCommand::Toggle)
    };
    let at_id = popup.with("highlight");
    let mut at = if was_open {
        ui.data(|d| d.get_temp(at_id)).unwrap_or(*selected)
    } else {
        *selected
    };
    let mut moved = !was_open;
    let mut leave = false;
    if was_open {
        let last = choices.len() - 1;
        ui.input_mut(|i| {
            let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
            let to = if key(egui::Key::ArrowDown) {
                Some(if at == last { 0 } else { at + 1 })
            } else if key(egui::Key::ArrowUp) {
                Some(if at == 0 { last } else { at - 1 })
            } else if key(egui::Key::Home) {
                Some(0)
            } else if key(egui::Key::End) {
                Some(last)
            } else {
                None
            };
            if let Some(to) = to {
                at = to;
                moved = true;
            }
            leave = key(egui::Key::Tab) || i.key_pressed(egui::Key::Escape);
        });
    }

    let mut picked = None;
    egui::Popup::from_response(&button)
        .open_memory(set)
        .gap(4.0)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let max = ui.ctx().content_rect().height() - 24.0;
            egui::ScrollArea::vertical().max_height(max).show(ui, |ui| {
                for (i, c) in choices.iter().enumerate() {
                    let (row, r) =
                        ui.allocate_exact_size(Vec2::new(WIDTH - 14.0, 36.0), Sense::click());
                    info(&r, egui::Role::RadioButton, i == *selected, c.label);
                    if r.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                        at = i;
                    }
                    if r.clicked() {
                        picked = Some(i);
                    }
                    if i == at {
                        ui.painter().rect_filled(row, 4.0, p.hover);
                        ui.painter().rect_stroke(
                            row,
                            4.0,
                            Stroke::new(2.0, p.accent_text),
                            StrokeKind::Inside,
                        );
                        if moved {
                            r.scroll_to_me(None);
                        }
                        ui.memory_mut(|m| {
                            m.request_focus(r.id);
                            m.set_focus_lock_filter(
                                r.id,
                                egui::EventFilter {
                                    tab: true,
                                    vertical_arrows: true,
                                    escape: true,
                                    ..Default::default()
                                },
                            );
                        });
                    }
                    choice_content(ui, row, c);
                    if i == *selected {
                        let check = Rect::from_center_size(
                            Pos2::new(row.right() - 18.0, row.center().y),
                            Vec2::splat(ICON),
                        );
                        icons::image(ui.ctx(), Icon::Check, ICON, p.accent_text)
                            .paint_at(ui, check);
                    }
                }
            });
        });
    ui.data_mut(|d| d.insert_temp(at_id, at));
    if let Some(i) = picked {
        *selected = i;
    }
    if picked.is_some() || leave {
        egui::Popup::close_id(ui.ctx(), popup);
        ui.memory_mut(|m| m.request_focus(button.id));
    }
}

/// Card with the surface gradient and a 1 px line border. Put rows inside and `divider` between them.
pub fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let p = Palette::of(ui.ctx());
    // the size is known after the content, and the gradient goes below it
    let below = ui.painter().add(egui::Shape::Noop);
    let done = egui::Frame::new()
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
    let fill = gradient(ui.ctx(), done.response.rect, 10.0, p.surface, false);
    ui.painter().set(below, fill);
    ui.add_space(8.0);
}

pub fn divider(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(8.0));
}

pub fn texts(ui: &mut Ui, title: &str, help: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(egui::RichText::new(title).font(semibold(14.0))).wrap());
        if !help.is_empty() {
            muted(ui, help);
        }
    });
}

/// Title and help on the left, control on the right.
pub fn row(ui: &mut Ui, title: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    egui::Sides::new()
        .shrink_left()
        .spacing(16.0)
        .show(ui, |ui| texts(ui, title, help), control);
}

/// Title and help above a wide control.
pub fn stack(ui: &mut Ui, title: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    texts(ui, title, help);
    control(ui);
}

/// `ctrl+alt+space` as the labels on the keys.
pub fn key_names(hotkey: &str) -> Vec<String> {
    hotkey
        .split('+')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .map(|k| {
            let mut c = k.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + &c.as_str().to_ascii_lowercase()
            })
        })
        .collect()
}

pub const KEYCAP_H: f32 = 24.0;

/// Draws one badge per key from `at` (top left). Gives the width used.
pub fn keycaps_at(painter: &egui::Painter, at: Pos2, hotkey: &str, p: &Palette) -> f32 {
    let mut x = 0.0;
    for name in key_names(hotkey) {
        let text = painter.layout_no_wrap(name, semibold(12.0), p.text);
        let w = (text.size().x + 14.0).max(KEYCAP_H);
        let cap = Rect::from_min_size(at + Vec2::new(x, 0.0), Vec2::new(w, KEYCAP_H));
        painter.rect_filled(cap, 4.0, p.hover);
        painter.rect_stroke(cap, 4.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
        // the thick lower edge makes it read as a key
        painter.hline(
            cap.x_range().shrink(3.0),
            cap.bottom() - 1.0,
            Stroke::new(2.0, p.off),
        );
        painter.galley(cap.center() - text.size() / 2.0, text, p.text);
        x += w + 4.0;
    }
    (x - 4.0f32).max(0.0)
}

pub fn muted(ui: &mut Ui, text: &str) {
    let c = Palette::of(ui.ctx()).muted;
    ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(c)).wrap());
}

pub fn input(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .margin(egui::Margin::symmetric(10, 8))
        .align(egui::Align2::LEFT_CENTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }

    fn ratio(a: Color32, b: Color32) -> f32 {
        let (x, y) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn a_glide_slows_down_and_turns_back_without_a_jump() {
        if reduce_motion() {
            return;
        }
        let ctx = egui::Context::default();
        let id = egui::Id::unique("glide-test");
        let at = |target| {
            let mut v = 0.0;
            let input = egui::RawInput {
                predicted_dt: 0.01,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| v = glide(ui.ctx(), id, target))
                .textures_delta
                .clear();
            v
        };
        let start = at(0.0);
        let (a, b) = (at(100.0), at(100.0));
        assert!(a > start && b > a && b < 100.0);
        assert!(b - a < a - start, "it slows down");
        let back = at(0.0);
        assert!(back < b && back > 0.0, "it turns back from where it is");
    }

    #[test]
    fn toggle_takes_clicks_in_32_pt() {
        let ctx = egui::Context::default();
        let mut height = 0.0;
        ctx.run_ui(Default::default(), |ui| {
            height = toggle(ui, &mut true, "x").interact_rect.height();
        })
        .textures_delta
        .clear();
        assert!(height >= 32.0, "{height}");
    }

    /// Text on a gradient, at its worst point: each stop and the steps between them.
    fn worst(fg: Color32, stops: Stops) -> f32 {
        (0..=16)
            .map(|i| ratio(fg, stops[0].lerp_to_gamma(stops[1], i as f32 / 16.0)))
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn contrast_of_text_and_marks() {
        for (name, p) in [("dark", Palette::DARK), ("light", Palette::LIGHT)] {
            let least = |what: &str, got: f32, want: f32| {
                assert!(got >= want, "{name} {what}: {got:.2} is below {want}");
            };
            let pages = [
                ("bg", [p.bg; 2]),
                ("hover", [p.hover; 2]),
                ("surface", p.surface),
            ];
            for (on, stops) in pages {
                for (what, fg) in [
                    ("text", p.text),
                    ("muted", p.muted),
                    ("accent_text", p.accent_text),
                    ("red", p.red),
                    ("green", p.green),
                ] {
                    least(&format!("{what} on {on}"), worst(fg, stops), 4.5);
                }
            }
            least("header text", worst(p.text, p.header), 4.5);
            for (on, stops) in [
                ("primary", p.primary),
                ("primary_hover", p.primary_hover),
                ("primary_press", p.primary_press),
                ("accent", [p.accent; 2]),
            ] {
                least(
                    &format!("on_accent on {on}"),
                    worst(p.on_accent, stops),
                    4.5,
                );
            }
            // control borders, the off toggle and the slider rail
            least("off on bg", ratio(p.off, p.bg), 3.0);
            least("off on surface", worst(p.off, p.surface), 3.0);
            least("knob on off", ratio(Color32::WHITE, p.off), 3.0);
            least("sweep on track", worst(p.track, p.primary), 3.0);
        }
    }
}
