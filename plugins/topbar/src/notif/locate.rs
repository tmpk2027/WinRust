//! Locating one conversation inside WeChat/QQ after its notification is clicked.
//! Neither app offers a public deep link to a conversation, and Windows does not hand a
//! notification listener the toast's launch arguments, so the honest best is: bring the app
//! forward, then ask UI Automation for the session row named after the sender and select it.
//! Only elements on the session-list side of the window count, and only a real UIA pattern
//! (invoke / select / default action) is used -- no synthetic mouse click at guessed pixels.
use windows::Win32::{
    Foundation::HWND,
    System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
    UI::Accessibility::*,
};

/// How well an element looks like `sender`'s session row. 0: not it.
fn score(name: &str, class: &str, sender: &str) -> i32 {
    let (name, sender) = (name.trim(), sender.trim());
    if name.is_empty() || sender.is_empty() {
        return 0;
    }
    let session = class.to_lowercase().contains("session") || class.to_lowercase().contains("chat");
    if name == sender {
        return if session { 110 } else { 100 };
    }
    if let Some(rest) = name.strip_prefix(sender) {
        // "张三 [2条] 你好", "张三：你好", "张三 你好" -- the row starts with the conversation
        if rest.starts_with([' ', ':', '：', '[', '(', '（']) {
            return if session { 100 } else { 90 };
        }
    }
    if session && name.contains(sender) {
        return 80;
    }
    0
}

/// Tries the patterns a session row may offer, on the element and a few ancestors
/// (the name often sits on a text child of the selectable cell).
unsafe fn act(ui: &IUIAutomation, el: &IUIAutomationElement) -> bool {
    let walker = ui.ControlViewWalker().ok();
    let mut cur = Some(el.clone());
    for _ in 0..5 {
        let Some(e) = cur else { break };
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            if p.Invoke().is_ok() {
                return true;
            }
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId) {
            if p.Select().is_ok() {
                return true;
            }
        }
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(UIA_LegacyIAccessiblePatternId) {
            if p.DoDefaultAction().is_ok() {
                return true;
            }
        }
        cur = walker.as_ref().and_then(|w| w.GetParentElement(&e).ok());
    }
    false
}

/// One look through `window` for `sender`'s session row; selects it when found.
pub(super) unsafe fn locate(window: HWND, sender: &str) -> bool {
    if window.is_invalid() || sender.trim().is_empty() {
        return false;
    }
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let Ok(ui) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return false };
    let Ok(root) = ui.ElementFromHandle(window) else { return false };
    let Ok(win) = root.CurrentBoundingRectangle() else { return false };
    let (Ok(cond), Ok(cache)) = (ui.CreateTrueCondition(), ui.CreateCacheRequest()) else { return false };
    for prop in [UIA_NamePropertyId, UIA_ClassNamePropertyId, UIA_BoundingRectanglePropertyId] {
        let _ = cache.AddProperty(prop);
    }
    let Ok(all) = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache) else { return false };
    let mut best: Option<(i32, IUIAutomationElement)> = None;
    for i in 0..all.Length().unwrap_or(0) {
        let Ok(el) = all.GetElement(i) else { continue };
        let name = el.CachedName().map(|s| s.to_string()).unwrap_or_default();
        let class = el.CachedClassName().map(|s| s.to_string()).unwrap_or_default();
        let mut s = score(&name, &class, sender);
        if s == 0 {
            continue;
        }
        let Ok(r) = el.CachedBoundingRectangle() else { continue };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // a session row: on the left of the window, row-sized, not the message pane's text
        if w < 60 || !(18..=140).contains(&h) || r.left > win.left + (win.right - win.left) * 55 / 100 {
            continue;
        }
        if r.left < win.left + (win.right - win.left) * 40 / 100 {
            s += 10;
        }
        if best.as_ref().is_none_or(|(b, _)| s > *b) {
            best = Some((s, el));
        }
    }
    let Some((s, el)) = best else { return false };
    s >= 90 && act(&ui, &el)
}

#[cfg(test)]
mod tests {
    #[test]
    fn session_rows_score_above_message_text() {
        assert!(super::score("张三", "mmui::ChatSessionCell", "张三") > super::score("张三", "", "张三"));
        assert!(super::score("张三 [2条] 你好", "mmui::ChatSessionCell", "张三") >= 90);
        assert!(super::score("张三：你好", "", "张三") >= 90);
        assert_eq!(super::score("你好张三", "", "张三"), 0); // message body mentioning the sender
        assert_eq!(super::score("张三丰", "", "张三"), 0); // a different conversation
        assert_eq!(super::score("", "ChatSessionCell", "张三"), 0);
    }
}
