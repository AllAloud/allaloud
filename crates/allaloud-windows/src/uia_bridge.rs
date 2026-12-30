//! Temporary native UIA handle bridge for the screen reader. MIT-derived from the
//! already-public reviewed AllAloud extension at dbfad15a; see crates/xa11y/LICENSE.
//! No duplicate provider, no automatic native activation.

//! One UI Automation element, found again by its RuntimeId and acted on: what a screen
//! reader needs for an element it read earlier through a cached tree walk.

use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayCreateVector, SafeArrayDestroy, SafeArrayGetDim,
    SafeArrayGetElemsize, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype,
    SafeArrayPutElement, SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_ARRAY, VT_I4, VT_R8};
use windows::Win32::UI::Accessibility::*;

/// A provider's missing or malformed IsPassword value is not evidence that
/// content may be acquired. Do not coerce VT_EMPTY, integers or reserved
/// unsupported-property values into false.
pub(crate) fn password_property(value: &VARIANT) -> Option<bool> {
    use windows::Win32::System::Variant::VT_BOOL;
    // SAFETY: inspect the discriminant on an initialized VARIANT; only the
    // actual Boolean arm is interpreted.
    unsafe {
        if (*value.Anonymous.Anonymous).vt != VT_BOOL {
            return None;
        }
        match (*value.Anonymous.Anonymous).Anonymous.boolVal.0 {
            0 => Some(false),
            -1 => Some(true),
            _ => None,
        }
    }
}

pub(crate) fn text_acquisition_allowed(element: &IUIAutomationElement) -> bool {
    use windows::Win32::UI::Accessibility::UIA_IsPasswordPropertyId;
    // SAFETY: content-free property query on the same valid UIA element
    // whose text would be requested. Ignore default false for unsupported
    // properties. A failed query cannot authorize a content read.
    unsafe {
        if !element
            .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
            .ok()
            .and_then(|value| password_property(&value))
            .is_some_and(|protected| !protected)
        {
            return false;
        }
        // A native edit's UIA proxy may falsely report IsPassword=false.
        // A null handle denotes a virtual provider element; a failed
        // handle/class query is not sufficient to admit content.
        element
            .CurrentNativeWindowHandle()
            .ok()
            .is_some_and(|hwnd| hwnd.0.is_null() || native_window_text_allowed(hwnd))
    }
}

pub(crate) fn native_window_text_allowed(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowLongW, GWL_STYLE};
    let mut class = [0u16; 128];
    // SAFETY: output buffer is initialized and sized; style read only.
    unsafe {
        let count = GetClassNameW(hwnd, &mut class);
        let Some(class) = usize::try_from(count)
            .ok()
            .filter(|&n| n > 0 && n < class.len() - 1)
            .and_then(|n| class.get(..n))
        else {
            return false;
        };
        if !String::from_utf16_lossy(class)
            .to_ascii_uppercase()
            .contains("EDIT")
        {
            return true;
        }
        const ES_PASSWORD: i32 = 0x20;
        SetLastError(ERROR_SUCCESS);
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        (style != 0 || GetLastError() == ERROR_SUCCESS) && style & ES_PASSWORD == 0
    }
}

/// A virtual focused element can have no native HWND of its own. Independently
/// reject a protected/unknown Win32 focus before focused text acquisition.
pub(crate) fn focused_native_window_allowed() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO,
    };
    // SAFETY: content-free queries, initialized out-structure, no input hooks.
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return false;
        }
        let thread = GetWindowThreadProcessId(foreground, None);
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        thread != 0
            && GetGUIThreadInfo(thread, &mut info).is_ok()
            && !info.hwndFocus.is_invalid()
            && native_window_text_allowed(info.hwndFocus)
    }
}

#[cfg(test)]
mod privacy_tests {
    use super::password_property;
    use windows::Win32::System::Variant::VARIANT;

    #[test]
    fn only_explicit_boolean_false_admits_text_acquisition() {
        assert_eq!(password_property(&VARIANT::from(false)), Some(false));
        assert_eq!(password_property(&VARIANT::from(true)), Some(true));
        assert_eq!(password_property(&VARIANT::default()), None);
        assert_eq!(password_property(&VARIANT::from(0i32)), None);
        assert_eq!(password_property(&VARIANT::from(1i32)), None);
    }
}

/// Own the provider's array and its optional access lock independently.
struct OwnedArray(*mut SAFEARRAY);
impl Drop for OwnedArray {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owns the array returned by the provider.
            let _ = unsafe { SafeArrayDestroy(self.0) };
        }
    }
}

struct ArrayAccess(*mut SAFEARRAY);
impl Drop for ArrayAccess {
    fn drop(&mut self) {
        // SAFETY: this guard exists only after successful SafeArrayAccessData.
        let _ = unsafe { SafeArrayUnaccessData(self.0) };
    }
}

/// SAFETY: owns a valid SAFEARRAY (or null); T must be the initialized scalar
/// type corresponding to vartype (only i32/VT_I4 and f64/VT_R8 here).
unsafe fn copy_vector<T: Copy>(
    sa: *mut SAFEARRAY,
    vartype: VARENUM,
    max_elements: usize,
) -> Option<Vec<T>> {
    let _owned = OwnedArray(sa);
    // SAFETY: the guard owns and retains this array for the duration of the copy.
    unsafe { copy_borrowed_vector(sa, vartype, max_elements) }
}

/// SAFETY: borrowed valid SAFEARRAY (or null), kept alive by its owner;
/// T must be the scalar type corresponding to vartype.
unsafe fn copy_borrowed_vector<T: Copy>(
    sa: *mut SAFEARRAY,
    vartype: VARENUM,
    max_elements: usize,
) -> Option<Vec<T>> {
    if sa.is_null()
        || unsafe { SafeArrayGetDim(sa) } != 1
        || unsafe { SafeArrayGetElemsize(sa) } as usize != std::mem::size_of::<T>()
        || unsafe { SafeArrayGetVartype(sa) }.ok()? != vartype
    {
        return None;
    }
    let lower = unsafe { SafeArrayGetLBound(sa, 1) }.ok()?;
    let upper = unsafe { SafeArrayGetUBound(sa, 1) }.ok()?;
    let count = usize::try_from(i64::from(upper) - i64::from(lower) + 1).ok()?;
    if count > max_elements {
        return None;
    }
    if count == 0 {
        return Some(Vec::new());
    }
    let mut data = core::ptr::null_mut();
    unsafe { SafeArrayAccessData(sa, &mut data) }.ok()?;
    let _access = ArrayAccess(sa);
    let data = data.cast::<T>();
    if data.is_null() || !data.is_aligned() {
        return None;
    }
    // SAFETY: scalar type/size, one-dimensional bounds and data alignment
    // verified; the array is locked for the duration of the bounded copy.
    Some(unsafe { std::slice::from_raw_parts(data, count) }.to_vec())
}

/// The element's RuntimeId: what identifies it while it exists. None if the
/// provider returns a malformed, empty or excessively large identity.
pub fn runtime_id(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    // SAFETY: ownership transferred by GetRuntimeId, documented VT_I4.
    unsafe { copy_vector::<i32>(element.GetRuntimeId().ok()?, VT_I4, 256) }
        .filter(|ids| !ids.is_empty())
}

/// Decode the RuntimeId in the metadata cache, without a per-node provider
/// call or destruction of the VARIANT-owned SAFEARRAY.
pub(crate) fn cached_runtime_id(value: &VARIANT) -> Option<Vec<i32>> {
    // SAFETY: check the variant discriminant before borrowing its array;
    // value owns the array and remains borrowed throughout the bounded copy.
    unsafe {
        if (*value.Anonymous.Anonymous).vt != VT_ARRAY | VT_I4 {
            return None;
        }
        copy_borrowed_vector::<i32>((*value.Anonymous.Anonymous).Anonymous.parray, VT_I4, 256)
            .filter(|ids| !ids.is_empty())
    }
}

/// The element below (or at) `root` whose RuntimeId is `id`: one search, run in the provider.
pub fn find_by_runtime_id(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
    id: &[i32],
) -> Option<IUIAutomationElement> {
    // SAFETY: a SAFEARRAY of VT_I4 built and filled here; the VARIANT takes ownership of it
    // and frees it when dropped. The UIA calls are on valid objects.
    unsafe {
        if id.is_empty() || id.len() > 256 {
            return None;
        }
        let count = u32::try_from(id.len()).ok()?;
        let sa = SafeArrayCreateVector(VT_I4, 0, count);
        if sa.is_null() {
            return None;
        }
        for (index, value) in id.iter().enumerate() {
            let index = i32::try_from(index).ok()?;
            if SafeArrayPutElement(sa, &index, (value as *const i32).cast()).is_err() {
                let _ = SafeArrayDestroy(sa);
                return None;
            }
        }
        let mut variant = VARIANT::default();
        (*variant.Anonymous.Anonymous).vt = VT_ARRAY | VT_I4;
        (*variant.Anonymous.Anonymous).Anonymous.parray = sa;
        let condition = uia
            .CreatePropertyCondition(UIA_RuntimeIdPropertyId, &variant)
            .ok()?;
        root.FindFirst(TreeScope_Subtree, &condition).ok()
    }
}

/// The list item at `index` (from 0) among `list`'s children in the control view, stepping
/// over the others (a details view's header): a Win32 list view's focused item, whose index
/// the list view gives while UI Automation gives the list as the focus. At most `max_steps`
/// children are looked at, each a call into the provider; `None` when `list` is not a list,
/// or its items are not its children (a list in groups).
pub fn nth_list_item(
    uia: &IUIAutomation,
    list: &IUIAutomationElement,
    index: usize,
    max_steps: usize,
) -> Option<IUIAutomationElement> {
    // SAFETY: UIA client calls on valid automation objects.
    unsafe {
        // The list read with its properties cached already says its type.
        let list_type = list
            .CachedControlType()
            .or_else(|_| list.CurrentControlType())
            .ok()?;
        if list_type != UIA_ListControlTypeId {
            return None;
        }
        let walker = uia.ControlViewWalker().ok()?;
        // Each step brings its child's type with it: one call into the list per child, not
        // two (second review, 2026-11-03).
        let request = uia.CreateCacheRequest().ok()?;
        request.AddProperty(UIA_ControlTypePropertyId).ok()?;
        let mut element = walker.GetFirstChildElementBuildCache(list, &request).ok()?;
        let mut items = 0;
        for _ in 0..max_steps {
            if element.CachedControlType().ok()? == UIA_ListItemControlTypeId {
                if items == index {
                    return Some(element);
                }
                items += 1;
            }
            element = walker
                .GetNextSiblingElementBuildCache(&element, &request)
                .ok()?;
        }
        None
    }
}

/// UI Automation's focused element for a focus event in `window`, unless UI Automation still
/// gives a window outside `window`'s top-level window: then `window`'s own element. Windows
/// sends an application's focus as its window comes to the front while UI Automation can still
/// answer with the last focus (the taskbar, as Programs and Features first opened on old-pc,
/// 2026-11-03).
pub fn focus_in_window(
    uia: &IUIAutomation,
    window: windows::Win32::Foundation::HWND,
) -> Option<IUIAutomationElement> {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowThreadProcessId, GA_ROOT};
    // SAFETY: UIA client calls on a valid automation object; plain Win32 queries on window
    // handles, a handle that is gone giving none.
    unsafe {
        let focused = uia.GetFocusedElement().ok();
        let mut window_process = 0u32;
        GetWindowThreadProcessId(window, Some(&mut window_process));
        let elsewhere = focused.as_ref().is_some_and(|element| {
            match element
                .CurrentNativeWindowHandle()
                .ok()
                .filter(|handle| !handle.is_invalid())
            {
                Some(handle) => GetAncestor(handle, GA_ROOT) != GetAncestor(window, GA_ROOT),
                // An element without a window of its own (a cell of Excel's grid) is
                // elsewhere when its process is not the window's: UI Automation still named
                // Excel's cell as AllAloud's dialog came to the front, and the dialog's title was
                // said over the cell (AllAloud live, 1135/s6, 2026-11-06).
                None => element.CurrentProcessId().ok().is_some_and(|process| {
                    window_process != 0 && u32::try_from(process).ok() != Some(window_process)
                }),
            }
        });
        if elsewhere && !window.is_invalid() {
            // A list's window stands for its selected item, which its own focus event names a
            // moment later: the list and then its item were said, the dialog's name twice
            // (AllAloud's Move to Monitor Cell, live 1135/s6).
            let own = uia.ElementFromHandle(window).ok();
            let selected = own.as_ref().and_then(|list| {
                let pattern: IUIAutomationSelectionPattern =
                    list.GetCurrentPatternAs(UIA_SelectionPatternId).ok()?;
                let items = pattern.GetCurrentSelection().ok()?;
                (items.Length().ok()? > 0)
                    .then(|| items.GetElement(0).ok())
                    .flatten()
            });
            selected.or(own).or(focused)
        } else {
            focused
        }
    }
}

/// Resolve a tree's single selected item when MSAA independently identifies
/// the focused child. Never guess an item by its index or name alone.
pub fn selected_tree_item(
    uia: &IUIAutomation,
    tree: &IUIAutomationElement,
    expected: &str,
) -> Option<IUIAutomationElement> {
    // SAFETY: read-only provider queries on valid automation elements.
    unsafe {
        if tree.CurrentControlType().ok()? != UIA_TreeControlTypeId {
            return None;
        }
        let pattern: IUIAutomationSelectionPattern =
            tree.GetCurrentPatternAs(UIA_SelectionPatternId).ok()?;
        let selected = pattern.GetCurrentSelection().ok()?;
        if selected.Length().ok()? != 1 {
            return None;
        }
        let item = selected.GetElement(0).ok()?;
        if item.CurrentControlType().ok()? != UIA_TreeItemControlTypeId
            || item.CurrentName().ok()? != expected
        {
            return None;
        }
        // Verify that the item is a descendant of the same tree.
        let walker = uia.RawViewWalker().ok()?;
        let mut parent = item.clone();
        for _ in 0..32 {
            parent = walker.GetParentElement(&parent).ok()?;
            if uia.CompareElements(tree, &parent).ok()?.as_bool() {
                return Some(item);
            }
        }
        None
    }
}

/// UI Automation's annotation types over the focused element's whole text, then over each of
/// its first `max_words` words, as lines to print: research for `allaloud-lab focus-text`, where a
/// page field's spelling marks are (a spelling error is AnnotationType_SpellingError, 60001).
pub fn focused_annotation_types(
    uia: &IUIAutomation,
    max_words: usize,
) -> windows::core::Result<Vec<String>> {
    let mut lines = Vec::new();
    // SAFETY: UIA client calls on valid automation objects.
    unsafe {
        let focused = uia.GetFocusedElement()?;
        let pattern: IUIAutomationTextPattern = focused.GetCurrentPatternAs(UIA_TextPatternId)?;
        let document = pattern.DocumentRange()?;
        let value = document.GetAttributeValue(UIA_AnnotationTypesAttributeId)?;
        lines.push(format!("uia document annotations: {value:?}"));
        let word = document.Clone()?;
        for _ in 0..max_words {
            word.ExpandToEnclosingUnit(TextUnit_Word)?;
            let text = word.GetText(64)?.to_string();
            if text.is_empty() {
                break;
            }
            let value = word.GetAttributeValue(UIA_AnnotationTypesAttributeId)?;
            lines.push(format!("uia word {text:?}: {value:?}"));
            if word.Move(TextUnit_Word, 1)? == 0 {
                break;
            }
        }
    }
    Ok(lines)
}

/// The names of the texts directly in window `hwnd`'s element, in order, in the control view:
/// a Store app's core window gives its own title and its page's ("Settings", "System"). At
/// most `max_children` children are looked at.
pub fn window_texts(
    uia: &IUIAutomation,
    hwnd: windows::Win32::Foundation::HWND,
    max_children: usize,
) -> Vec<String> {
    let mut texts = Vec::new();
    // SAFETY: UIA client calls on valid automation objects.
    unsafe {
        let (Ok(window), Ok(walker), Ok(request)) = (
            uia.ElementFromHandle(hwnd),
            uia.ControlViewWalker(),
            uia.CreateCacheRequest(),
        ) else {
            return texts;
        };
        // Each step brings its child's type and name with it: one call into the application
        // per child, not three (second review, 2026-11-03: 4 to 13 ms of a Settings focus).
        if request.AddProperty(UIA_ControlTypePropertyId).is_err()
            || request.AddProperty(UIA_NamePropertyId).is_err()
        {
            return texts;
        }
        let mut child = walker
            .GetFirstChildElementBuildCache(&window, &request)
            .ok();
        for _ in 0..max_children {
            let Some(element) = child else { break };
            if element.CachedControlType().ok() == Some(UIA_TextControlTypeId) {
                if let Ok(name) = element.CachedName() {
                    let name = name.to_string();
                    if !name.trim().is_empty() {
                        texts.push(name);
                    }
                }
            }
            child = walker
                .GetNextSiblingElementBuildCache(&element, &request)
                .ok();
        }
    }
    texts
}

/// The element's default action, by the first pattern it has: Invoke (a link or button),
/// Toggle (a check box), SelectionItem (a radio button or tab), then MSAA's default action.
pub fn do_default_action(element: &IUIAutomationElement) -> windows::core::Result<()> {
    // SAFETY: pattern calls on a valid element.
    unsafe {
        if let Ok(invoke) =
            element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        {
            return invoke.Invoke();
        }
        if let Ok(toggle) =
            element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        {
            return toggle.Toggle();
        }
        if let Ok(select) = element
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            return select.Select();
        }
        element
            .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )?
            .DoDefaultAction()
    }
}

/// The rectangles a text range is drawn in, as `(left, top, right, bottom)` in physical
/// desktop pixels: one per line it spans, in order. Empty if the call fails or the SAFEARRAY is
/// not the 1-D array of `f64` quadruples (left, top, width, height) UIA documents.
pub fn text_range_rectangles(range: &IUIAutomationTextRange) -> Vec<(i32, i32, i32, i32)> {
    // SAFETY: ownership transferred by GetBoundingRectangles, documented VT_R8.
    let Some(values) = (unsafe {
        range
            .GetBoundingRectangles()
            .ok()
            .and_then(|sa| copy_vector::<f64>(sa, VT_R8, 40_000))
    }) else {
        return Vec::new();
    };
    let (rects, remainder) = values.as_chunks::<4>();
    if !remainder.is_empty() {
        return Vec::new();
    }
    rects
        .iter()
        .filter_map(|&[left, top, width, height]| {
            let right = left + width;
            let bottom = top + height;
            if width < 0.0
                || height < 0.0
                || [left, top, right, bottom]
                    .iter()
                    .any(|v| !v.is_finite() || *v < f64::from(i32::MIN) || *v > f64::from(i32::MAX))
            {
                return None;
            }
            Some((
                left.round() as i32,
                top.round() as i32,
                right.round() as i32,
                bottom.round() as i32,
            ))
        })
        .collect()
}

#[cfg(test)]
mod array_tests {
    use super::*;

    #[test]
    fn variant_cached_runtime_id_can_be_borrowed_repeatedly() -> windows::core::Result<()> {
        let mut value = VARIANT::default();
        // SAFETY: OleAut creates the scalar array; the VARIANT takes ownership
        // immediately, so error paths and eventual Drop release it exactly once.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            if array.is_null() {
                return Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_OUTOFMEMORY,
                ));
            }
            (*value.Anonymous.Anonymous).vt = VT_ARRAY | VT_I4;
            (*value.Anonymous.Anonymous).Anonymous.parray = array;
            for (index, id) in [12i32, 34].iter().enumerate() {
                let index = index as i32;
                SafeArrayPutElement(array, &index, (id as *const i32).cast())?;
            }
        }
        assert_eq!(cached_runtime_id(&value), Some(vec![12, 34]));
        assert_eq!(cached_runtime_id(&value), Some(vec![12, 34]));
        assert!(cached_runtime_id(&VARIANT::from(0i32)).is_none());
        Ok(())
    }

    #[test]
    fn scalar_arrays_validate_type_bounds_and_empty_data() {
        // SAFETY: arrays allocated and initialized by OleAut; copy_vector consumes them.
        unsafe {
            assert!(copy_vector::<i32>(core::ptr::null_mut(), VT_I4, 8).is_none());
            assert!(copy_vector::<i32>(SafeArrayCreateVector(VT_R8, 0, 2), VT_I4, 8).is_none());
            assert!(copy_vector::<i32>(SafeArrayCreateVector(VT_I4, 0, 9), VT_I4, 8).is_none());
            assert_eq!(
                copy_vector::<i32>(SafeArrayCreateVector(VT_I4, 0, 0), VT_I4, 8),
                Some(Vec::new())
            );
            let sa = SafeArrayCreateVector(VT_I4, 0, 2);
            assert!(!sa.is_null());
            assert!(SafeArrayPutElement(sa, &0, (&12i32 as *const i32).cast()).is_ok());
            assert!(SafeArrayPutElement(sa, &1, (&34i32 as *const i32).cast()).is_ok());
            assert_eq!(copy_vector::<i32>(sa, VT_I4, 8), Some(vec![12, 34]));
        }
    }
}
