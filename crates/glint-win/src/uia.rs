//! UI Automation tree of a window. Reads names and geometry only, never field contents.
use crate::{Rect, Result, fail};
use std::collections::VecDeque;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::core::Interface;

pub const MAX_NODES: usize = 256;
pub const MAX_CONTROLS: usize = 64;
const MAX_DEPTH: usize = 24;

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

/// Native selected state, read only for roles that have one.
fn selected_state(el: &IUIAutomationElement, role: &str) -> Option<bool> {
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
            let root = self.auto.ElementFromHandle(HWND(hwnd as *mut _))?;
            let walker = self.auto.ControlViewWalker()?;
            let mut queue = VecDeque::from([(root, 0usize)]);
            let mut controls = 0;
            while let Some((el, depth)) = queue.pop_front() {
                if nodes.len() >= MAX_NODES {
                    break;
                }
                if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                    continue;
                }
                if !el
                    .CurrentIsOffscreen()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
                {
                    let role = role_name(el.CurrentControlType().map(|t| t.0).unwrap_or(0));
                    let can_invoke = el.GetCurrentPattern(UIA_InvokePatternId).is_ok();
                    let is_control = controls < MAX_CONTROLS && actionable(role, can_invoke);
                    let r = el.CurrentBoundingRectangle().unwrap_or_default();
                    let named = el
                        .CurrentName()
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
                            enabled: el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false),
                            can_invoke,
                            is_control,
                            selected: selected_state(&el, role),
                        });
                        self.elements.push(el.clone());
                    }
                }
                if depth < MAX_DEPTH {
                    let mut child = walker.GetFirstChildElement(&el).ok();
                    while let Some(c) = child {
                        child = walker.GetNextSiblingElement(&c).ok();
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

    /// Click an element from the last snapshot without moving the mouse.
    /// Fails if the element has no invoke pattern.
    pub fn invoke(&self, id: usize) -> Result<()> {
        let el = self
            .elements
            .get(id)
            .ok_or_else(|| fail("unknown element id"))?;
        // SAFETY: COM calls on interfaces we own.
        unsafe {
            let pattern: IUIAutomationInvokePattern =
                el.GetCurrentPattern(UIA_InvokePatternId)?.cast()?;
            pattern.Invoke()
        }
    }
}

/// Grab `area` with the password fields of every visible window blacked out, also of windows
/// behind others. Fails closed: a window that cannot be checked gives an error, not a picture.
// shortcut: no z-order math, so a field hidden behind another window also blacks out what covers it.
pub fn grab_masked(uia: &Uia, area: Rect) -> Result<image::RgbaImage> {
    let mut img = crate::capture::grab(area)?;
    let own = std::process::id();
    for w in crate::apps::visible_windows() {
        if w.pid == own || !overlaps(w.rect, area) {
            continue;
        }
        // a hung window would block the query, so hide all of it
        if w.hung {
            crate::capture::black_out(&mut img, area, &[w.rect]);
            continue;
        }
        match uia.password_rects(w.hwnd) {
            Ok(r) => crate::capture::black_out(&mut img, area, &r),
            // closed since the list was made
            Err(_) if !crate::apps::exists(w.hwnd) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(img)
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
