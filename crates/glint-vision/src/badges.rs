//! Number badges for controls. Pure logic: the caller draws them.
use glint_win::{Rect, uia::Node};

/// Most badges shown at once.
pub const MAX_BADGES: usize = 48;
const SIZE: i32 = 28;
const GAP: i32 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    /// 1-based number the user says ("click 3").
    pub number: usize,
    /// `Node::id` of the control, for `Uia::invoke`.
    pub control_id: usize,
    pub control: Rect,
    /// Where to draw the badge.
    pub label: Rect,
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Number the usable controls in reading order (top to bottom, then left to right)
/// and place each label beside its control: left, above, right, then inside the
/// top-left corner. A candidate must stay on `screen` and not cover another badge or control.
pub fn assign(nodes: &[Node], screen: Rect) -> Vec<Badge> {
    let mut usable: Vec<&Node> = nodes
        .iter()
        .filter(|n| n.is_control && n.enabled && n.rect.width() > 2 && n.rect.height() > 2)
        .filter(|n| overlaps(&n.rect, &screen))
        .collect();
    usable.sort_by_key(|n| (n.rect.top, n.rect.left));
    usable.truncate(MAX_BADGES);
    let controls: Vec<Rect> = usable.iter().map(|n| n.rect).collect();
    let mut badges: Vec<Badge> = Vec::new();
    for (i, n) in usable.iter().enumerate() {
        let r = n.rect;
        let at = |left: i32, top: i32| Rect {
            left,
            top,
            right: left + SIZE,
            bottom: top + SIZE,
        };
        let mid = r.top + (r.height() - SIZE) / 2;
        let candidates = [
            at(r.left - SIZE - GAP, mid),
            at(r.left, r.top - SIZE - GAP),
            at(r.right + GAP, mid),
            at(r.left, r.top),
        ];
        let inside = |c: &Rect| {
            c.left >= screen.left
                && c.top >= screen.top
                && c.right <= screen.right
                && c.bottom <= screen.bottom
        };
        let free = |c: &Rect| {
            !badges.iter().any(|b| overlaps(&b.label, c))
                && !controls.iter().any(|o| overlaps(o, c))
        };
        let label = candidates[..3]
            .iter()
            .find(|c| inside(c) && free(c))
            .copied()
            .unwrap_or(candidates[3]);
        badges.push(Badge {
            number: i + 1,
            control_id: n.id,
            control: r,
            label,
        });
    }
    badges
}

/// The badge for a spoken or typed number, if it exists.
pub fn by_number(badges: &[Badge], number: usize) -> Option<&Badge> {
    badges.iter().find(|b| b.number == number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: usize, l: i32, t: i32) -> Node {
        Node {
            selected: None,
            id,
            name: format!("n{id}"),
            role: "Button",
            rect: Rect {
                left: l,
                top: t,
                right: l + 80,
                bottom: t + 30,
            },
            enabled: true,
            can_invoke: true,
            is_control: true,
        }
    }
    const SCREEN: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn numbers_in_reading_order() {
        let b = assign(
            &[node(0, 500, 300), node(1, 100, 100), node(2, 300, 100)],
            SCREEN,
        );
        let ids: Vec<usize> = b.iter().map(|b| b.control_id).collect();
        assert_eq!(ids, vec![1, 2, 0]);
        assert_eq!(b[0].number, 1);
        assert_eq!(by_number(&b, 3).unwrap().control_id, 0);
    }

    #[test]
    fn skips_disabled_and_caps() {
        let mut off = node(0, 10, 10);
        off.enabled = false;
        assert!(assign(&[off], SCREEN).is_empty());
        let many: Vec<Node> = (0..60)
            .map(|i| node(i, 10 + (i as i32 % 10) * 150, 10 + (i as i32 / 10) * 100))
            .collect();
        assert_eq!(assign(&many, SCREEN).len(), MAX_BADGES);
    }

    #[test]
    fn edge_control_uses_fallback_side() {
        let b = assign(&[node(0, 0, 500)], SCREEN);
        assert_eq!((b[0].label.left, b[0].label.top), (0, 500 - SIZE - GAP));
    }
}
