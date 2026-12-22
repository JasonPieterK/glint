//! Hugeicons (free set, MIT, see assets/icons/LICENSE) and the Glint logo.
//! The PNG files come from scripts/make-icons.ps1.
use eframe::egui::{self, Color32, TextureFilter, TextureHandle, TextureOptions, Vec2};

macro_rules! icons {
    ($($name:ident => $file:literal,)*) => {
        #[allow(dead_code)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name,)* }

        impl Icon {
            #[cfg(test)]
            const ALL: &[Icon] = &[$(Icon::$name,)*];

            fn png(self) -> &'static [u8] {
                match self {
                    $(Icon::$name => include_bytes!(concat!("../../../assets/icons/png/", $file, ".png")),)*
                }
            }
        }
    };
}

icons! {
    AiBrain => "ai-brain",
    Alert => "alert",
    ArrowRight => "arrow-right",
    Camera => "camera",
    Cancel => "cancel-01",
    Check => "check",
    Clock => "clock",
    Computer => "computer",
    Delete => "delete",
    Download => "download",
    Eye => "eye",
    FileLog => "file-log",
    Folder => "folder",
    Home => "home",
    Info => "info",
    Key => "key",
    Keyboard => "keyboard",
    Language => "language",
    Logo => "logo",
    Mic => "mic",
    MicOff => "mic-off",
    Monitor => "monitor",
    MouseCursor => "mouse-cursor",
    Pause => "pause",
    Play => "play",
    Plus => "plus",
    Refresh => "refresh",
    Search => "search",
    Send => "send",
    Settings => "settings",
    Shield => "shield",
    SignIn => "sign-in",
    Stop => "stop",
    User => "user",
    Voice => "voice",
    Deepseek => "../providers/deepseek",
    Gemini => "../providers/gemini",
    Openai => "../providers/openai",
    Openrouter => "../providers/openrouter",
    Qwen => "../providers/qwen",
    Trustedrouter => "../providers/trustedrouter",
    Vercel => "../providers/vercel",
}

fn decode(icon: Icon) -> egui::ColorImage {
    let img = image::load_from_memory(icon.png())
        .expect("embedded PNG is valid")
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, &img)
}

pub fn texture(ctx: &egui::Context, icon: Icon) -> TextureHandle {
    let id = egui::Id::unique(("glint-icon", icon));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    // Mipmaps keep a 64 px source crisp at 18 pt.
    let options = TextureOptions {
        mipmap_mode: Some(TextureFilter::Linear),
        ..TextureOptions::LINEAR
    };
    let t = ctx.load_texture(format!("icon-{icon:?}"), decode(icon), options);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Image widget, for buttons and `ui.put`. `color` multiplies the pixels:
/// use the text color for icons and `Color32::WHITE` for `Icon::Logo` and color logos.
pub fn image(ctx: &egui::Context, icon: Icon, size: f32, color: Color32) -> egui::Image<'static> {
    let t = texture(ctx, icon);
    egui::Image::from_texture((t.id(), Vec2::splat(size))).tint(color)
}

/// Adds the icon to the layout.
pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let img = image(ui.ctx(), icon, size, color);
    ui.add(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_decodes() {
        for &i in Icon::ALL {
            assert_eq!(decode(i).resolution(), [64, 64], "{i:?}");
        }
    }
}
