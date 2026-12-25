//! Motion of the pill: one spring for its size and corner radius, and the crossfade of its content.
use eframe::egui::{self, Rect, Vec2, epaint::ClippedShape};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Square root of the stiffness, mass 1. Damping is 2 x omega, so nothing bounces:
/// k=420 c=41 to grow, k=625 c=50 to shrink.
const GROW: f32 = 20.494;
const SHRINK: f32 = 25.0;
/// Longest time step, so a stalled frame does not turn into a jump.
pub const MAX_DT: f32 = 1.0 / 30.0;

const OUT: f32 = 0.08;
const IN_DELAY: f32 = 0.04;
const IN: f32 = 0.16;
const REDUCED: f32 = 0.12;
const RISE: f32 = 4.0;

/// Width, height, corner radius.
type State = [f32; 3];

/// Fully round up to `round_h`, a card above it.
fn state(size: Vec2, round_h: f32) -> State {
    let radius = if size.y <= round_h {
        size.y / 2.0
    } else {
        10.0
    };
    [size.x, size.y, radius]
}

pub struct Morph {
    at: State,
    vel: State,
    to: State,
    omega: f32,
    round_h: f32,
}

impl Morph {
    pub fn new(size: Vec2, round_h: f32) -> Self {
        let at = state(size, round_h);
        Self {
            at,
            vel: [0.0; 3],
            to: at,
            omega: GROW,
            round_h,
        }
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.at[0], self.at[1])
    }

    pub fn radius(&self) -> f32 {
        self.at[2].min(self.at[1] / 2.0)
    }

    #[cfg(test)]
    pub fn rests(&self) -> bool {
        self.at == self.to
    }

    /// Velocity stays, so a new target in mid-flight only bends the path.
    pub fn aim(&mut self, size: Vec2) {
        let to = state(size, self.round_h);
        if to != self.to {
            let grows = to[0] * to[1] >= self.at[0] * self.at[1];
            self.omega = if grows { GROW } else { SHRINK };
            self.to = to;
        }
    }

    pub fn snap(&mut self) {
        self.at = self.to;
        self.vel = [0.0; 3];
    }

    /// Advance by `dt` seconds. True while it moves.
    /// This is the exact solution, not a numeric step: the path is the same at each frame rate.
    pub fn step(&mut self, dt: f32) -> bool {
        let w = self.omega;
        let decay = (-w * dt).exp();
        for i in 0..3 {
            let off = self.at[i] - self.to[i];
            let b = self.vel[i] + w * off;
            self.at[i] = self.to[i] + (off + b * dt) * decay;
            self.vel[i] = (self.vel[i] - w * b * dt) * decay;
        }
        let still =
            (0..3).all(|i| (self.at[i] - self.to[i]).abs() < 0.3 && self.vel[i].abs() < 3.0);
        if still {
            self.snap();
        }
        !still
    }
}

/// `cubic-bezier(.23,1,.32,1)`.
pub fn ease_out(x: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let bez = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if bez(0.23, 0.32, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(1.0, 1.0, (lo + hi) / 2.0)
}

/// Crossfade of one part of the pill. The old content is a copy of its painted shapes,
/// so it cannot take a click or the focus.
#[derive(Default)]
pub struct Fade {
    key: Option<u64>,
    /// Start of the running fade. None at rest.
    start: Option<f64>,
    old: Vec<ClippedShape>,
    /// The shapes of the last frame and the left edge of the pill they were painted at.
    last: Vec<ClippedShape>,
    left: f32,
    from: usize,
}

impl Fade {
    /// A new `key` starts a fade from what the last frame showed. Then paints the old content.
    /// Gives the opacity and the offset down of the new content.
    pub fn begin(
        &mut self,
        painter: &egui::Painter,
        pill: Rect,
        key: impl Hash,
        now: f64,
        reduce: bool,
    ) -> (f32, f32) {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        let key = Some(h.finish());
        if self.key != key {
            if self.key.is_some() {
                self.old = std::mem::take(&mut self.last);
                self.start = Some(now);
            }
            self.key = key;
        }
        let (out, alpha, drop) = match self.start {
            Some(at) => mix((now - at) as f32, reduce),
            None => (0.0, 1.0, 0.0),
        };
        if alpha >= 1.0 {
            self.start = None;
        }
        if out <= 0.0 {
            self.old.clear();
        }
        // the old content rides on the left edge of the pill, like the new content
        let shift = Vec2::new(pill.left() - self.left, 0.0);
        self.left = pill.left();
        for s in &mut self.old {
            s.clip_rect = s.clip_rect.translate(shift);
            s.shape.translate(shift);
            let mut p = painter.with_clip_rect(s.clip_rect.intersect(painter.clip_rect()));
            p.set_opacity(out);
            p.add(s.shape.clone());
        }
        self.from = painter.ctx().graphics(|g| {
            g.get(painter.layer_id())
                .map_or(0, |l| l.all_entries().len())
        });
        (alpha, drop)
    }

    /// Call after the new content is painted: keeps a copy for the next fade.
    pub fn end(&mut self, painter: &egui::Painter) {
        self.last = painter.ctx().graphics(|g| {
            g.get(painter.layer_id()).map_or_else(Vec::new, |l| {
                l.all_entries().skip(self.from).cloned().collect()
            })
        });
    }

    pub fn active(&self) -> bool {
        self.start.is_some()
    }
}

/// Opacity of the old content, opacity of the new content and its offset down, `t` seconds in.
fn mix(t: f32, reduce: bool) -> (f32, f32, f32) {
    if reduce {
        let a = (t / REDUCED).clamp(0.0, 1.0);
        return (1.0 - a, a, 0.0);
    }
    let a = ease_out((t - IN_DELAY) / IN);
    ((1.0 - t / OUT).clamp(0.0, 1.0), a, RISE * (1.0 - a))
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: Vec2 = Vec2::new(236.0, 52.0);
    const CARD: Vec2 = Vec2::new(420.0, 340.0);

    fn path(hz: u32, from: Vec2, to: Vec2) -> Vec<State> {
        let mut m = Morph::new(from, 68.0);
        m.aim(to);
        (0..hz / 2)
            .map(|_| {
                m.step(1.0 / hz as f32);
                m.at
            })
            .collect()
    }

    #[test]
    fn same_path_at_60_and_144_hz() {
        for (from, to) in [(REST, CARD), (CARD, REST)] {
            let (a, b) = (path(60, from, to), path(144, from, to));
            // both have a frame at each twelfth of a second
            for n in 1..=6 {
                for i in 0..3 {
                    let d = (a[n * 5 - 1][i] - b[n * 12 - 1][i]).abs();
                    assert!(d < 1.0, "frame {n} axis {i}: {d}");
                }
            }
        }
    }

    #[test]
    fn settles_fast_without_overshoot() {
        for (from, to, frames) in [(REST, CARD, 30), (CARD, REST, 27)] {
            let end = state(to, 68.0);
            let p = path(60, from, to);
            for s in &p {
                for i in 0..3 {
                    let way = (end[i] - state(from, 68.0)[i]).signum();
                    assert!((s[i] - end[i]) * way < 1.0);
                }
            }
            assert_eq!(p[frames - 1], end);
        }
    }

    #[test]
    fn new_target_keeps_the_velocity() {
        let mut m = Morph::new(REST, 68.0);
        m.aim(CARD);
        for _ in 0..5 {
            m.step(1.0 / 60.0);
        }
        let (at, vel) = (m.at, m.vel);
        m.aim(REST);
        assert_eq!(m.vel, vel);
        m.step(1e-5);
        for i in 0..3 {
            assert!((m.at[i] - at[i]).abs() < 0.1);
            assert!((m.vel[i] - vel[i]).abs() < 0.01 * vel[i].abs().max(100.0));
        }
    }

    #[test]
    fn radius_is_continuous() {
        for (from, to) in [(REST, CARD), (CARD, REST), (REST, Vec2::new(380.0, 100.0))] {
            let mut m = Morph::new(from, 68.0);
            m.aim(to);
            let mut last = m.radius();
            for _ in 0..500 {
                m.step(0.001);
                assert!((m.radius() - last).abs() < 0.5);
                last = m.radius();
            }
        }
        assert_eq!(Morph::new(REST, 68.0).radius(), 26.0);
        assert_eq!(Morph::new(CARD, 68.0).radius(), 10.0);
    }

    #[test]
    fn crossfade_times() {
        assert_eq!(mix(0.0, false), (1.0, 0.0, RISE));
        assert_eq!(mix(0.21, false), (0.0, 1.0, 0.0));
        assert!(mix(0.079, false).0 > 0.0 && mix(0.08, false).0 == 0.0);
        assert_eq!(mix(0.04, false).1, 0.0);
        // reduced motion: 120 ms and no offset
        assert_eq!(mix(0.06, true).2, 0.0);
        assert_eq!(mix(0.12, true), (0.0, 1.0, 0.0));
        assert!(ease_out(0.3) > 0.7);
    }
}
