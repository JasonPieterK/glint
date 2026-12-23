//! Shapes of the services the pill connects: the screen overlay and live voice.
use glint_core::desktop::{Badge, Rect};

pub trait OverlayApi: Send + Sync {
    fn show_badges(&self, b: Vec<Badge>);
    fn hide_badges(&self);
    fn point_at(&self, x: i32, y: i32, label: &str);
    fn circle(&self, r: Rect);
    fn highlight(&self, r: Rect);
    fn cursor_to(&self, x: i32, y: i32);
    /// Short ring on the spot that is about to be clicked.
    fn tap(&self, x: i32, y: i32);
    fn clear(&self);
    fn record_screen(&self, start: bool) -> Result<(), String>;
}

pub trait LiveApi: Send + Sync {
    fn start(&self) -> Result<(), String>;
    fn stop(&self);
    fn is_active(&self) -> bool;
}
