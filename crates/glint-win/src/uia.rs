//! UI Automation tree of a window. The snapshot reads names and geometry only. `value` reads one
//! control on request, to check an action; password fields are never in a snapshot.
use crate::{Rect, Result, fail};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::IsHungAppWindow;
use windows::core::Interface;

/// Elements one snapshot visits.
pub const MAX_NODES: usize = 1024;
pub const MAX_CONTROLS: usize = 64;
/// Page controls that go before the toolbars. The rest of the 64 is kept for the toolbars.
const PAGE_FIRST: usize = 48;
const MAX_DEPTH: usize = 24;
/// A snapshot stops here and gives what it has. A window that needs longer for its whole tree
/// is walked element by element for `BIG_FOR`.
const WALK_LIMIT: Duration = Duration::from_millis(400);
const BIG_FOR: Duration = Duration::from_secs(30);
/// How long a program may take to answer one read. Windows waits 20 seconds by default, and an
/// action keeps that: a button that opens a dialog can answer late.
const READ_MS: u32 = 1000;
const SCAN_MS: u32 = 3000;
const ACT_MS: u32 = 20_000;

/// Message of a click that was refused, so no caller retries it with a blind mouse click.
pub const NOT_CLICKED: &str = "The control is covered, off screen or gone. Nothing was clicked. If a dialog covers it, answer or close the dialog first.";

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
    auto: IUIAutomation2,
    elements: Vec<IUIAutomationElement>,
    /// The window whose whole tree took too long, and when.
    big: Option<(isize, Instant)>,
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

/// Native selected or toggled state from the cache, only for roles that have one.
fn selected_state(el: &IUIAutomationElement, role: &str) -> Option<bool> {
    let read = |id| {
        // SAFETY: reads the cache of an element we own. `true` leaves out the default value that
        // an element without this state would give.
        let v = unsafe { el.GetCachedPropertyValueEx(id, true) }.ok()?;
        Some(v)
    };
    match role {
        "CheckBox" | "Button" => i32::try_from(&read(UIA_ToggleToggleStatePropertyId)?)
            .ok()
            .map(|s| s == ToggleState_On.0),
        "Tab" | "RadioButton" | "ListItem" | "TreeItem" => {
            bool::try_from(&read(UIA_SelectionItemIsSelectedPropertyId)?).ok()
        }
        _ => None,
    }
}

/// What the walk needs to know about one element.
struct Seen {
    password: bool,
    offscreen: bool,
    node: Node,
}

/// Read one element from its cache.
fn seen(el: &IUIAutomationElement) -> Seen {
    // SAFETY: reads the cache of an element we own.
    unsafe {
        let role = role_name(el.CachedControlType().map(|t| t.0).unwrap_or(0));
        let can_invoke = el
            .GetCachedPropertyValue(UIA_IsInvokePatternAvailablePropertyId)
            .is_ok_and(|v| bool::try_from(&v).unwrap_or(false));
        let r = el.CachedBoundingRectangle().unwrap_or_default();
        Seen {
            password: el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(false),
            offscreen: el.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false),
            node: Node {
                id: 0,
                name: el
                    .CachedName()
                    .map(|b| String::from_utf16_lossy(&b))
                    .unwrap_or_default(),
                role,
                rect: Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
                enabled: el.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                can_invoke,
                is_control: actionable(role, can_invoke),
                selected: selected_state(el, role),
            },
        }
    }
}

/// Page content is 0, toolbars are 2, all else is 1.
fn rank(parent: usize, role: &str) -> usize {
    match role {
        _ if parent != 1 => parent,
        "Document" => 0,
        "ToolBar" => 2,
        _ => 1,
    }
}

/// Breadth first, page content before toolbars, so a long toolbar cannot push a control of the
/// page off the list. `kids` gets the number of elements that may still be visited.
fn walk<T>(
    root: T,
    read: impl Fn(&T) -> Seen,
    kids: impl Fn(&T, usize) -> Vec<T>,
    late: impl Fn() -> bool,
) -> Vec<(T, Node)> {
    let mut queues: [VecDeque<(T, usize)>; 3] = Default::default();
    queues[1].push_back((root, 0));
    let mut found: Vec<(usize, T, Node)> = Vec::new();
    let (mut visited, mut controls, mut on_page) = (0, 0, 0);
    while visited < MAX_NODES && controls < MAX_CONTROLS && !late() {
        let order = if on_page < PAGE_FIRST {
            [0, 1, 2]
        } else {
            [1, 2, 0]
        };
        let Some(q) = order.into_iter().find(|&q| !queues[q].is_empty()) else {
            break;
        };
        let (el, depth) = queues[q].pop_front().expect("not empty");
        visited += 1;
        let Seen {
            password,
            offscreen,
            node,
        } = read(&el);
        if password {
            continue;
        }
        let rank = rank(q, node.role);
        if depth < MAX_DEPTH {
            let waiting: usize = queues.iter().map(VecDeque::len).sum();
            let room = MAX_NODES.saturating_sub(visited + waiting);
            queues[rank].extend(kids(&el, room).into_iter().map(|k| (k, depth + 1)));
        }
        if !offscreen && (node.is_control || !node.name.is_empty()) {
            controls += usize::from(node.is_control);
            on_page += usize::from(node.is_control && rank == 0);
            found.push((rank, el, node));
        }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|(_, el, node)| (el, node)).collect()
}

impl Uia {
    pub fn new() -> Result<Self> {
        // SAFETY: COM init may report "already initialised"; both outcomes are fine to ignore.
        let auto = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?
        };
        Ok(Self {
            auto,
            elements: Vec::new(),
            big: None,
        })
    }

    /// Run `f` with a limit on each answer of the other program.
    fn within<T>(&self, ms: u32, f: impl FnOnce() -> T) -> T {
        // SAFETY: plain setters on an interface we own.
        let _ = unsafe { self.auto.SetTransactionTimeout(ms) };
        let out = f();
        let _ = unsafe { self.auto.SetTransactionTimeout(ACT_MS) };
        out
    }

    /// Controls and named elements of a window, page content first: up to 64 controls. Skips
    /// password fields and offscreen elements. Replaces the previous snapshot.
    pub fn snapshot(&mut self, hwnd: isize) -> Result<Vec<Node>> {
        self.elements.clear();
        // SAFETY: read-only query; any value is accepted.
        if unsafe { IsHungAppWindow(HWND(hwnd as *mut _)) }.as_bool() {
            return Err(fail("The window does not respond."));
        }
        let found = self.within(READ_MS, || self.read_tree(hwnd));
        let (found, slow) = found?;
        if slow {
            self.big = Some((hwnd, Instant::now()));
        }
        let mut nodes = Vec::with_capacity(found.len());
        for (el, mut node) in found {
            node.id = self.elements.len();
            self.elements.push(el);
            nodes.push(node);
        }
        Ok(nodes)
    }

    /// The elements of a window, and whether its whole tree took too long to read.
    #[allow(clippy::type_complexity)]
    fn read_tree(&self, hwnd: isize) -> Result<(Vec<(IUIAutomationElement, Node)>, bool)> {
        let start = Instant::now();
        let big = self
            .big
            .is_some_and(|(h, at)| h == hwnd && at.elapsed() < BIG_FOR);
        // SAFETY: COM calls on interfaces we own; every returned element is held by value.
        unsafe {
            let cache = self.auto.CreateCacheRequest()?;
            for p in [
                UIA_IsPasswordPropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_ControlTypePropertyId,
                UIA_IsInvokePatternAvailablePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_NamePropertyId,
                UIA_IsEnabledPropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
            ] {
                cache.AddProperty(p)?;
            }
            cache.SetTreeFilter(&self.auto.ControlViewCondition()?)?;
            if !big {
                // one call to the other program for the whole window
                cache.SetTreeScope(TreeScope_Subtree)?;
            }
            let root = self
                .auto
                .ElementFromHandleBuildCache(HWND(hwnd as *mut _), &cache)?;
            if !big {
                let slow = start.elapsed() > WALK_LIMIT;
                let kids = |el: &IUIAutomationElement, room: usize| {
                    let Ok(all) = el.GetCachedChildren() else {
                        return Vec::new();
                    };
                    let n = all.Length().unwrap_or(0).min(room as i32);
                    (0..n).filter_map(|i| all.GetElement(i).ok()).collect()
                };
                return Ok((walk(root, seen, kids, || false), slow));
            }
            let walker = self.auto.ControlViewWalker()?;
            let late = || start.elapsed() > WALK_LIMIT;
            let kids = |el: &IUIAutomationElement, room: usize| {
                let mut out = Vec::new();
                let mut next = walker.GetFirstChildElementBuildCache(el, &cache).ok();
                while let Some(c) = next.filter(|_| out.len() < room && !late()) {
                    next = walker.GetNextSiblingElementBuildCache(&c, &cache).ok();
                    out.push(c);
                }
                out
            };
            Ok((walk(root, seen, kids, late), false))
        }
    }

    /// Bounding boxes of every password field in a window, so a screenshot can black them out.
    pub fn password_rects(&self, hwnd: isize) -> Result<Vec<Rect>> {
        let start = Instant::now();
        let found = self.within(SCAN_MS, || self.find_passwords(hwnd))?;
        // a search that ran into the limit can leave out a part of the window without an error
        if start.elapsed() >= Duration::from_millis(SCAN_MS.into()) {
            return Err(fail("The password check took too long."));
        }
        Ok(found)
    }

    fn find_passwords(&self, hwnd: isize) -> Result<Vec<Rect>> {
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
                let r = found.GetElement(i)?.CurrentBoundingRectangle()?;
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
fn probe<T: Send + 'static>(
    read: impl FnOnce(&IUIAutomation) -> Option<T> + Send + 'static,
) -> Option<T> {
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

/// Text of the field with the keyboard. None for a password field.
pub fn focused_value() -> Option<String> {
    probe(|auto| {
        // SAFETY: COM calls on interfaces we own.
        unsafe {
            let el = auto.GetFocusedElement().ok()?;
            if el.CurrentIsPassword().ok()?.as_bool() {
                return None;
            }
            let p: IUIAutomationValuePattern = pattern(&el, UIA_ValuePatternId)?;
            let v = p.CurrentValue().ok()?;
            Some(String::from_utf16_lossy(&v))
        }
    })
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
/// behind others. Fails closed: a window that cannot be checked is hidden as a whole.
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
            ask.push(w);
        }
    }
    let handles: Vec<isize> = ask.iter().map(|w| w.hwnd).collect();
    for (w, found) in ask.iter().zip(password_rects_of(uia, &handles)) {
        // a window that closed meanwhile can still be in the picture, so it is hidden too
        let hide = found.unwrap_or_else(|_| vec![w.rect]);
        crate::capture::black_out(&mut img, area, &hide);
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

    /// (role, name, children)
    struct El(&'static str, String, Vec<El>);

    fn el(role: &'static str, name: &str, kids: Vec<El>) -> El {
        El(role, name.into(), kids)
    }

    fn names(root: &El) -> Vec<&str> {
        let read = |e: &&El| Seen {
            password: e.1 == "Password",
            offscreen: false,
            node: Node {
                id: 0,
                name: e.1.clone(),
                role: e.0,
                rect: Rect::default(),
                enabled: true,
                can_invoke: false,
                is_control: actionable(e.0, false),
                selected: None,
            },
        };
        let found = walk(root, read, |e, n| e.2.iter().take(n).collect(), || false);
        found.iter().map(|(e, _)| e.1.as_str()).collect()
    }

    fn buttons(prefix: &str, n: usize) -> Vec<El> {
        (0..n)
            .map(|i| el("Button", &format!("{prefix} {i}"), vec![]))
            .collect()
    }

    #[test]
    fn a_long_toolbar_leaves_room_for_the_page() {
        let page = el("Pane", "", vec![el("Document", "", buttons("page", 100))]);
        let bar = el("ToolBar", "", buttons("tool", 100));
        let window = el("Window", "", vec![bar, page]);
        let got = names(&window);
        assert_eq!(got.len(), MAX_CONTROLS);
        assert_eq!((got[0], got[PAGE_FIRST - 1]), ("page 0", "page 47"));
        assert_eq!(got[PAGE_FIRST], "tool 0");
        // a page with little on it leaves the rest to the toolbar, and the other way around
        let page = el("Document", "", buttons("page", 3));
        let bar = el("ToolBar", "", buttons("tool", 100));
        assert_eq!(names(&el("Window", "", vec![bar, page])).len(), 64);
        let page = el("Document", "", buttons("page", 100));
        assert_eq!(names(&el("Window", "", vec![page])).len(), 64);
    }

    #[test]
    fn a_walk_skips_passwords_and_stops_at_the_node_limit() {
        let secret = el("Edit", "Password", buttons("inside", 1));
        let window = el("Window", "", vec![secret, el("Button", "OK", vec![])]);
        assert_eq!(names(&window), ["OK"]);
        let texts = (0..5000).map(|_| el("Text", "x", vec![])).collect();
        assert!(names(&el("Window", "", texts)).len() < MAX_NODES);
    }

    #[test]
    fn roles() {
        assert_eq!(role_name(UIA_ButtonControlTypeId.0), "Button");
        assert_eq!(role_name(0), "Other");
        assert!(actionable("Other", true) && !actionable("Text", false));
    }
}
