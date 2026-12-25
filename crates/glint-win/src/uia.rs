//! UI Automation tree of a window. The snapshot reads names and geometry only. `value` reads one
//! control on request, to check an action; password fields are never in a snapshot.
use crate::{Rect, Result, fail};
use std::collections::VecDeque;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::core::Interface;

pub const MAX_NODES: usize = 256;
pub const MAX_CONTROLS: usize = 64;
const MAX_DEPTH: usize = 24;

/// Message of a click that was refused, so no caller retries it with a blind mouse click.
pub const NOT_CLICKED: &str = "The control is covered, off screen or gone. Nothing was clicked.";

#[derive(Clone, Debug)]
pub struct Node {
    /// Index for [`Uia::invoke`]. Valid until the next `snapshot`.
    pub id: usize,
    pub name: String,
    /// For example "Button", "Edit", "MenuItem".
    pub role: &'static str,
    pub rect: Rect,
    pub enabled: bool,
    pub can_invoke: bool,
    /// Something the user can act on (counts toward the 64 control cap).
    pub is_control: bool,
    /// Selected state of tabs, radio buttons and list items. None when unknown.
    pub selected: Option<bool>,
}

/// What a key press or a mouse click reaches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Empty when the element has no name. A label inside a button gives two lines.
    pub name: String,
    /// See [`role_name`].
    pub role: String,
}

/// A program that does not answer in this time counts as unreadable.
const PROBE_LIMIT: std::time::Duration = std::time::Duration::from_millis(500);
/// How far up from a label its button can be.
const PROBE_PARENTS: usize = 6;

/// UI Automation session. Not Send: keep it on the thread that made it.
pub struct Uia {
    auto: IUIAutomation,
    elements: Vec<IUIAutomationElement>,
}

/// Role name for a UIA control type id.
#[allow(non_upper_case_globals)] // windows crate names its constants in PascalCase
pub fn role_name(id: i32) -> &'static str {
    match UIA_CONTROLTYPE_ID(id) {
        UIA_ButtonControlTypeId => "Button",
        UIA_CheckBoxControlTypeId => "CheckBox",
        UIA_ComboBoxControlTypeId => "ComboBox",
        UIA_EditControlTypeId => "Edit",
        UIA_HyperlinkControlTypeId => "Link",
        UIA_ListItemControlTypeId => "ListItem",
        UIA_MenuItemControlTypeId => "MenuItem",
        UIA_RadioButtonControlTypeId => "RadioButton",
        UIA_TabItemControlTypeId => "Tab",
        UIA_TreeItemControlTypeId => "TreeItem",
        UIA_SplitButtonControlTypeId => "SplitButton",
        UIA_SliderControlTypeId => "Slider",
        UIA_TextControlTypeId => "Text",
        UIA_WindowControlTypeId => "Window",
        UIA_PaneControlTypeId => "Pane",
        UIA_GroupControlTypeId => "Group",
        UIA_ListControlTypeId => "List",
        UIA_MenuControlTypeId => "Menu",
        UIA_ToolBarControlTypeId => "ToolBar",
        UIA_DocumentControlTypeId => "Document",
        UIA_ImageControlTypeId => "Image",
        _ => "Other",
    }
}

fn actionable(role: &str, can_invoke: bool) -> bool {
    can_invoke
        || matches!(
            role,
            "Button"
                | "CheckBox"
                | "ComboBox"
                | "Edit"
                | "Link"
                | "ListItem"
                | "MenuItem"
                | "RadioButton"
                | "Tab"
                | "TreeItem"
                | "SplitButton"
                | "Slider"
        )
}

/// A pattern of an element. None when it has none: UIA then returns a null pointer.
fn pattern<T: Interface>(el: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: COM calls on an element we own.
    unsafe { el.GetCurrentPattern(id).ok()?.cast().ok() }
}

/// Native selected or toggled state, read only for roles that have one.
fn selected_state(el: &IUIAutomationElement, role: &str) -> Option<bool> {
    if matches!(role, "CheckBox" | "Button") {
        let p: IUIAutomationTogglePattern = pattern(el, UIA_TogglePatternId)?;
        // SAFETY: COM call on a pattern we own.
        return unsafe { p.CurrentToggleState() }
            .ok()
            .map(|s| s == ToggleState_On);
    }
    if !matches!(role, "Tab" | "RadioButton" | "ListItem" | "TreeItem") {
        return None;
    }
    // SAFETY: COM calls on an element we own; any failure means "unknown".
    unsafe {
        let p: IUIAutomationSelectionItemPattern = el
            .GetCurrentPattern(UIA_SelectionItemPatternId)
            .ok()?
            .cast()
            .ok()?;
        p.CurrentIsSelected().ok().map(|b| b.as_bool())
    }
}

impl Uia {
    pub fn new() -> Result<Self> {
        // SAFETY: COM init may report "already initialised"; both outcomes are fine to ignore.
        let auto = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?
        };
        Ok(Self {
            auto,
            elements: Vec::new(),
        })
    }

    /// Walk the window breadth first: up to 256 nodes, 64 controls. Skips password
    /// fields and offscreen elements. Replaces the previous snapshot.
    pub fn snapshot(&mut self, hwnd: isize) -> Result<Vec<Node>> {
        self.elements.clear();
        let mut nodes = Vec::new();
        // SAFETY: COM calls on interfaces we own; every returned element is held by value.
        unsafe {
            // one round trip per element instead of one per property
            let cache = self.auto.CreateCacheRequest()?;
            for p in [
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_ControlTypePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_NamePropertyId,
                UIA_IsEnabledPropertyId,
            ] {
                cache.AddProperty(p)?;
            }
            let root = self
                .auto
                .ElementFromHandleBuildCache(HWND(hwnd as *mut _), &cache)?;
            let walker = self.auto.ControlViewWalker()?;
            let mut queue = VecDeque::from([(root, 0usize)]);
            let mut controls = 0;
            while let Some((el, depth)) = queue.pop_front() {
                if nodes.len() >= MAX_NODES {
                    break;
                }
                if el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                if !el.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false) {
                    let role = role_name(el.CachedControlType().map(|t| t.0).unwrap_or(0));
                    let can_invoke = el
                        .GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId)
                        .is_ok_and(|v| bool::try_from(&v).unwrap_or(false));
                    let is_control = controls < MAX_CONTROLS && actionable(role, can_invoke);
                    let r = el.CachedBoundingRectangle().unwrap_or_default();
                    let named = el
                        .CachedName()
                        .map(|b| String::from_utf16_lossy(&b))
                        .unwrap_or_default();
                    if is_control || !named.is_empty() {
                        controls += is_control as usize;
                        nodes.push(Node {
                            id: self.elements.len(),
                            name: named,
                            role,
                            rect: Rect {
                                left: r.left,
                                top: r.top,
                                right: r.right,
                                bottom: r.bottom,
                            },
                            enabled: el.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                            can_invoke,
                            is_control,
                            selected: selected_state(&el, role),
                        });
                        self.elements.push(el.clone());
                    }
                }
                if depth < MAX_DEPTH {
                    let mut child = walker.GetFirstChildElementBuildCache(&el, &cache).ok();
                    while let Some(c) = child {
                        child = walker.GetNextSiblingElementBuildCache(&c, &cache).ok();
                        queue.push_back((c, depth + 1));
                    }
                }
            }
        }
        Ok(nodes)
    }

    /// Bounding boxes of every password field in a window, so a screenshot can black them out.
    pub fn password_rects(&self, hwnd: isize) -> Result<Vec<Rect>> {
        let mut out = Vec::new();
        // SAFETY: COM calls on interfaces we own; every element is held by value.
        unsafe {
            let root = self.auto.ElementFromHandle(HWND(hwnd as *mut _))?;
            let cond = self.auto.CreatePropertyCondition(
                UIA_IsPasswordPropertyId,
                &windows::Win32::System::Variant::VARIANT::from(true),
            )?;
            let found = root.FindAll(TreeScope_Descendants, &cond)?;
            for i in 0..found.Length()? {
                let r = found
                    .GetElement(i)?
                    .CurrentBoundingRectangle()
                    .unwrap_or_default();
                out.push(Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                });
            }
        }
        Ok(out)
    }

    fn element(&self, id: usize) -> Result<&IUIAutomationElement> {
        self.elements.get(id).ok_or_else(|| fail(NOT_CLICKED))
    }

    /// Current value of an element from the last snapshot. None when it has none.
    pub fn value(&self, id: usize) -> Option<String> {
        let el = self.element(id).ok()?;
        let p: IUIAutomationValuePattern = pattern(el, UIA_ValuePatternId)?;
        // SAFETY: COM call on a pattern we own.
        unsafe { p.CurrentValue() }
            .ok()
            .map(|v| String::from_utf16_lossy(&v))
    }

    /// Press an element from the last snapshot: its own patterns first (no mouse move), then a
    /// mouse click on a point that is checked to belong to it.
    pub fn invoke(&self, id: usize) -> Result<()> {
        let el = self.element(id)?;
        // SAFETY: COM calls on patterns we own.
        let done = unsafe {
            if let Some(p) = pattern::<IUIAutomationInvokePattern>(el, UIA_InvokePatternId) {
                p.Invoke().is_ok()
            } else if let Some(p) = pattern::<IUIAutomationTogglePattern>(el, UIA_TogglePatternId) {
                p.Toggle().is_ok()
            } else if let Some(p) =
                pattern::<IUIAutomationSelectionItemPattern>(el, UIA_SelectionItemPatternId)
            {
                p.Select().is_ok()
            } else if let Some(p) =
                pattern::<IUIAutomationExpandCollapsePattern>(el, UIA_ExpandCollapsePatternId)
            {
                if p.CurrentExpandCollapseState().ok() == Some(ExpandCollapseState_Expanded) {
                    p.Collapse().is_ok()
                } else {
                    p.Expand().is_ok()
                }
            } else {
                false
            }
        };
        if done {
            return Ok(());
        }
        let (x, y) = self.point_of(id)?;
        crate::input::move_to(x, y)?;
        crate::input::click(crate::input::Button::Left, false)
    }

    /// Where a mouse click reaches this element now. Scrolls it into view first, reads a fresh
    /// rectangle, and fails when something else is at that point.
    pub fn point_of(&self, id: usize) -> Result<(i32, i32)> {
        let el = self.element(id)?;
        let refused = || fail(NOT_CLICKED);
        // SAFETY: COM calls on interfaces we own; every element is held by value.
        unsafe {
            if el.CurrentIsOffscreen().map_err(|_| refused())?.as_bool()
                && let Some(p) =
                    pattern::<IUIAutomationScrollItemPattern>(el, UIA_ScrollItemPatternId)
            {
                let _ = p.ScrollIntoView();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let r = el.CurrentBoundingRectangle().map_err(|_| refused())?;
            if r.right <= r.left
                || r.bottom <= r.top
                || el.CurrentIsOffscreen().map_err(|_| refused())?.as_bool()
            {
                return Err(refused());
            }
            let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let walker = self.auto.ControlViewWalker()?;
            let mut at = self.auto.ElementFromPoint(POINT { x, y }).ok();
            for _ in 0..=MAX_DEPTH {
                let Some(e) = at else { break };
                if self.auto.CompareElements(&e, el).is_ok_and(|b| b.as_bool()) {
                    return Ok((x, y));
                }
                at = walker.GetParentElement(&e).ok();
            }
        }
        Err(refused())
    }
}

/// Read on a thread of its own: a call into a hung program can block for many seconds.
fn probe(read: impl FnOnce(&IUIAutomation) -> Option<Found> + Send + 'static) -> Option<Found> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok(uia) = Uia::new() {
            let _ = tx.send(read(&uia.auto));
        }
    });
    rx.recv_timeout(PROBE_LIMIT).ok().flatten()
}

/// Name and role of an element. None for our own windows.
fn found(el: &IUIAutomationElement) -> Option<Found> {
    // SAFETY: COM calls on an element we own.
    unsafe {
        if el.CurrentProcessId().ok()? as u32 == std::process::id() {
            return None;
        }
        Some(Found {
            name: String::from_utf16_lossy(&el.CurrentName().unwrap_or_default()),
            role: role_name(el.CurrentControlType().ok()?.0).into(),
        })
    }
}

/// The element with the keyboard. None when it cannot be read in time.
pub fn focused() -> Option<Found> {
    // SAFETY: COM call on an interface we own.
    probe(|auto| found(&unsafe { auto.GetFocusedElement() }.ok()?))
}

/// The element under a point, with the name of the button or link around it.
pub fn element_at(x: i32, y: i32) -> Option<Found> {
    probe(move |auto| {
        // SAFETY: COM calls on interfaces we own; every element is held by value.
        unsafe {
            let hit = auto.ElementFromPoint(POINT { x, y }).ok()?;
            let own = found(&hit)?;
            let walker = auto.ControlViewWalker().ok()?;
            let mut at = hit;
            for _ in 0..PROBE_PARENTS {
                let f = found(&at)?;
                if actionable(&f.role, false) {
                    let name = match own.name.trim() {
                        "" => f.name,
                        n if n == f.name.trim() => f.name,
                        n => format!("{n}\n{}", f.name),
                    };
                    return Some(Found { name, role: f.role });
                }
                if matches!(f.role.as_str(), "Document" | "Pane" | "Window") {
                    break;
                }
                match walker.GetParentElement(&at) {
                    Ok(p) => at = p,
                    Err(_) => break,
                }
            }
            Some(own)
        }
    })
}

/// Grab `area` with the password fields of every visible window blacked out, also of windows
/// behind others. Fails closed: a window that cannot be checked gives an error, not a picture.
// shortcut: no z-order math, so a field hidden behind another window also blacks out what covers it.
pub fn grab_masked(uia: &Uia, area: Rect) -> Result<image::RgbaImage> {
    let mut img = crate::capture::grab(area)?;
    let own = std::process::id();
    let mut ask = Vec::new();
    for w in crate::apps::visible_windows() {
        if w.pid == own || !overlaps(w.rect, area) {
            continue;
        }
        // a hung window would block the query, so hide all of it
        if w.hung {
            crate::capture::black_out(&mut img, area, &[w.rect]);
        } else {
            ask.push(w.hwnd);
        }
    }
    for (hwnd, found) in ask.iter().zip(password_rects_of(uia, &ask)) {
        match found {
            Ok(r) => crate::capture::black_out(&mut img, area, &r),
            // closed since the list was made
            Err(_) if !crate::apps::exists(*hwnd) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(img)
}

/// Threads for the password check: a few slow windows must not add up.
const SCANNERS: usize = 4;

/// `password_rects` of each window, in the order given.
fn password_rects_of(uia: &Uia, windows: &[isize]) -> Vec<Result<Vec<Rect>>> {
    if windows.len() < 2 {
        return windows.iter().map(|&h| uia.password_rects(h)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let take = || next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut out: Vec<(usize, Result<Vec<Rect>>)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..SCANNERS.min(windows.len()))
            .map(|_| {
                s.spawn(|| {
                    // Uia is not Send, so each thread has its own
                    let own = Uia::new();
                    let mut done = Vec::new();
                    loop {
                        let i = take();
                        let Some(&h) = windows.get(i) else { break };
                        done.push((
                            i,
                            match &own {
                                Ok(u) => u.password_rects(h),
                                Err(e) => Err(e.clone()),
                            },
                        ));
                    }
                    done
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().expect("password scan"))
            .collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap() {
        let r = |left, right| Rect {
            left,
            top: 0,
            right,
            bottom: 10,
        };
        assert!(overlaps(r(0, 10), r(5, 20)));
        assert!(!overlaps(r(0, 10), r(10, 20)));
        assert!(!overlaps(r(-32000, -31900), r(0, 1920)));
    }

    #[test]
    fn roles() {
        assert_eq!(role_name(UIA_ButtonControlTypeId.0), "Button");
        assert_eq!(role_name(0), "Other");
        assert!(actionable("Other", true) && !actionable("Text", false));
    }
}
