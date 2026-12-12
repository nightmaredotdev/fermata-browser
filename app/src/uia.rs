//! Screen readers (Narrator, NVDA, JAWS) through UI Automation. The toolbar is drawn
//! with GDI, so Windows cannot see its parts by itself: this describes them, the tabs
//! (selectable) and the settings and window buttons (pressable), and announces what
//! Fermata shows in passing (toasts, the marked row of a list). The address box is a
//! standard edit control and pages are described by the engine.
//!
//! Nothing here runs until a screen reader asks for the toolbar, and every element is
//! made on request and dropped after, so it costs no memory otherwise.

// Windows' names for UI Automation's constants are kept as they are.
#![allow(non_upper_case_globals)]

use std::mem::ManuallyDrop;
use windows::core::{implement, Error, IUnknown, IUnknownImpl, Interface, Result, BOOL, BSTR};
use windows::Win32::Foundation::{
    HWND, LPARAM, LRESULT, RECT, VARIANT_FALSE, VARIANT_TRUE, WPARAM,
};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{
    VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_BSTR, VT_I4,
};
use windows::Win32::UI::Accessibility::*;

/// A part of the toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The tab strip, holding the tabs.
    Tabs,
    Tab(u64),
    Settings,
    Minimize,
    Maximize,
    Close,
}

/// A part as it is now (see `toolbar::accessible`).
pub struct Item {
    pub part: Part,
    pub name: String,
    /// "asleep, muted" and such, for tabs.
    pub status: String,
    /// On screen.
    pub rect: RECT,
    pub selected: bool,
    /// A tab scrolled out of the strip.
    pub offscreen: bool,
}

/// Answers WM_GETOBJECT for the toolbar window: the toolbar, if a screen reader asks.
pub fn get_object(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let root: IRawElementProviderSimple = Root { hwnd }.into();
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) })
}

/// Names the address box for screen readers ("Address and search"), the first time
/// one asks about it. Windows describes the box itself; only its name is added.
pub fn name_address_box(edit: HWND) {
    use std::cell::Cell;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::WindowsAndMessaging::{CHILDID_SELF, OBJID_CLIENT};
    thread_local! {
        static NAMED: Cell<bool> = const { Cell::new(false) };
    }
    if NAMED.replace(true) {
        return;
    }
    unsafe {
        if let Ok(services) = CoCreateInstance::<_, IAccPropServices>(
            &CLSID_AccPropServices,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            let _ = services.SetHwndPropStr(
                edit,
                OBJID_CLIENT.0 as u32,
                CHILDID_SELF,
                PROPID_ACC_NAME,
                windows::core::w!("Address and search"),
            );
        }
    }
}

/// Says `text` through the screen reader, if one is running.
/// Whether a screen reader (or another UI Automation client) is running.
pub fn listening() -> bool {
    unsafe { UiaClientsAreListening().as_bool() }
}

pub fn announce(hwnd: HWND, text: &str) {
    unsafe {
        if !listening() {
            return;
        }
        let root: IRawElementProviderSimple = Root { hwnd }.into();
        let _ = UiaRaiseNotificationEvent(
            &root,
            NotificationKind_Other,
            NotificationProcessing_ImportantMostRecent,
            &BSTR::from(text),
            &BSTR::from("fermata"),
        );
    }
}

/// Tells a screen reader another tab became the active one.
pub fn tab_selected(hwnd: HWND, id: u64) {
    unsafe {
        if !listening() {
            return;
        }
        let tab: IRawElementProviderSimple = Element {
            hwnd,
            part: Part::Tab(id),
        }
        .into();
        let _ = UiaRaiseAutomationEvent(&tab, UIA_SelectionItem_ElementSelectedEventId);
    }
}

/// No element: a null result, which UI Automation reads as "none".
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn variant(vt: VARENUM, value: VARIANT_0_0_0) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: value,
            }),
        },
    }
}

fn text(value: &str) -> VARIANT {
    variant(
        VT_BSTR,
        VARIANT_0_0_0 {
            bstrVal: ManuallyDrop::new(BSTR::from(value)),
        },
    )
}

fn number(value: i32) -> VARIANT {
    variant(VT_I4, VARIANT_0_0_0 { lVal: value })
}

fn flag(value: bool) -> VARIANT {
    let value = if value { VARIANT_TRUE } else { VARIANT_FALSE };
    variant(VT_BOOL, VARIANT_0_0_0 { boolVal: value })
}

fn area(rect: RECT) -> UiaRect {
    UiaRect {
        left: f64::from(rect.left),
        top: f64::from(rect.top),
        width: f64::from(rect.right - rect.left),
        height: f64::from(rect.bottom - rect.top),
    }
}

fn inside(rect: &RECT, x: f64, y: f64) -> bool {
    x >= f64::from(rect.left)
        && x < f64::from(rect.right)
        && y >= f64::from(rect.top)
        && y < f64::from(rect.bottom)
}

/// The parts that share a parent: the tabs, or the strip and the buttons.
fn siblings(part: Part, items: &[Item]) -> Vec<Part> {
    match part {
        Part::Tab(_) => items
            .iter()
            .filter(|item| matches!(item.part, Part::Tab(_)))
            .map(|item| item.part)
            .collect(),
        _ => std::iter::once(Part::Tabs)
            .chain(
                items
                    .iter()
                    .filter(|item| !matches!(item.part, Part::Tab(_)))
                    .map(|item| item.part),
            )
            .collect(),
    }
}

/// The toolbar window itself, the root of its parts.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Root {
    hwnd: HWND,
}

impl Root {
    fn element(&self, part: Part) -> IRawElementProviderFragment {
        Element {
            hwnd: self.hwnd,
            part,
        }
        .into()
    }
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        none()
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match property {
            UIA_ControlTypePropertyId => number(UIA_ToolBarControlTypeId.0),
            UIA_NamePropertyId => text("Fermata toolbar"),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        match direction {
            NavigateDirection_FirstChild => Ok(self.element(Part::Tabs)),
            NavigateDirection_LastChild => Ok(self.element(Part::Close)),
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        // The window's own id, from the host provider.
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // The window's own rectangle, from the host provider.
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let (strip, items) = crate::toolbar::accessible();
        if let Some(item) = items
            .iter()
            .find(|item| !item.offscreen && inside(&item.rect, x, y))
        {
            return Ok(self.element(item.part));
        }
        if inside(&strip, x, y) {
            return Ok(self.element(Part::Tabs));
        }
        none()
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        // Keyboard focus is never on a drawn part: it is in the address box or the page.
        none()
    }
}

/// One part of the toolbar, looked up again on every question so it is never stale.
#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    ISelectionItemProvider
)]
struct Element {
    hwnd: HWND,
    part: Part,
}

impl Element {
    fn other(&self, part: Part) -> IRawElementProviderFragment {
        Element {
            hwnd: self.hwnd,
            part,
        }
        .into()
    }

    fn root(&self) -> IRawElementProviderFragment {
        Root { hwnd: self.hwnd }.into()
    }

    /// The part as it is now, `None` for the strip or a tab that closed.
    fn item(&self) -> Option<Item> {
        crate::toolbar::accessible()
            .1
            .into_iter()
            .find(|item| item.part == self.part)
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        match (pattern, self.part) {
            (UIA_SelectionItemPatternId, Part::Tab(_)) => {
                Ok(self.to_interface::<ISelectionItemProvider>().into())
            }
            (
                UIA_InvokePatternId,
                Part::Settings | Part::Minimize | Part::Maximize | Part::Close,
            ) => Ok(self.to_interface::<IInvokeProvider>().into()),
            _ => none(),
        }
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let kind = match self.part {
            Part::Tabs => UIA_TabControlTypeId,
            Part::Tab(_) => UIA_TabItemControlTypeId,
            _ => UIA_ButtonControlTypeId,
        };
        if property == UIA_ControlTypePropertyId {
            return Ok(number(kind.0));
        }
        if self.part == Part::Tabs {
            return Ok(match property {
                UIA_NamePropertyId => text("Tabs"),
                UIA_AutomationIdPropertyId => text("tabs"),
                _ => VARIANT::default(),
            });
        }
        let Some(item) = self.item() else {
            return Ok(VARIANT::default());
        };
        Ok(match property {
            UIA_NamePropertyId => text(&item.name),
            UIA_ItemStatusPropertyId if !item.status.is_empty() => text(&item.status),
            UIA_AutomationIdPropertyId => text(match self.part {
                Part::Tab(_) => "tab",
                Part::Settings => "settings",
                Part::Minimize => "minimize",
                Part::Maximize => "maximize",
                _ => "close",
            }),
            UIA_AcceleratorKeyPropertyId => match self.part {
                Part::Settings => text("Ctrl+,"),
                Part::Close => text("Alt+F4"),
                _ => VARIANT::default(),
            },
            UIA_IsOffscreenPropertyId => flag(item.offscreen),
            UIA_IsKeyboardFocusablePropertyId => flag(false),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        none()
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let items = crate::toolbar::accessible().1;
        match direction {
            NavigateDirection_Parent => Ok(match self.part {
                Part::Tab(_) => self.other(Part::Tabs),
                _ => self.root(),
            }),
            NavigateDirection_FirstChild | NavigateDirection_LastChild => {
                if self.part != Part::Tabs {
                    return none();
                }
                let tabs = items
                    .iter()
                    .filter(|item| matches!(item.part, Part::Tab(_)));
                let mut tabs = tabs;
                let tab = if direction == NavigateDirection_FirstChild {
                    tabs.next()
                } else {
                    tabs.next_back()
                };
                tab.map_or_else(none, |tab| Ok(self.other(tab.part)))
            }
            NavigateDirection_NextSibling | NavigateDirection_PreviousSibling => {
                let parts = siblings(self.part, &items);
                let Some(index) = parts.iter().position(|part| *part == self.part) else {
                    return none();
                };
                let next = if direction == NavigateDirection_NextSibling {
                    parts.get(index + 1)
                } else {
                    index.checked_sub(1).and_then(|index| parts.get(index))
                };
                next.map_or_else(none, |part| Ok(self.other(*part)))
            }
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        let id = match self.part {
            Part::Tabs => 1,
            Part::Settings => 2,
            Part::Minimize => 3,
            Part::Maximize => 4,
            Part::Close => 5,
            Part::Tab(id) => 16 + (id as i32 & 0x0fff_ffff),
        };
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            if array.is_null() {
                return none();
            }
            for (index, value) in [(0i32, UiaAppendRuntimeId as i32), (1, id)] {
                SafeArrayPutElement(array, &index, &value as *const i32 as *const _)?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        if self.part == Part::Tabs {
            return Ok(area(crate::toolbar::accessible().0));
        }
        Ok(self
            .item()
            .filter(|item| !item.offscreen)
            .map_or_else(UiaRect::default, |item| area(item.rect)))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut windows::Win32::System::Com::SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        let root: IRawElementProviderFragmentRoot = Root { hwnd: self.hwnd }.into();
        Ok(root)
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        // Done after this call returns, as UI Automation expects.
        match self.part {
            Part::Settings => crate::toolbar::show_settings(),
            Part::Minimize => crate::window::minimize(),
            Part::Maximize => crate::window::toggle_maximize(),
            Part::Close => crate::window::close(),
            _ => {}
        }
        Ok(())
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        if let Part::Tab(id) = self.part {
            crate::window::post_action(crate::browser::Action::Activate(id));
        }
        Ok(())
    }

    fn AddToSelection(&self) -> Result<()> {
        self.Select()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Ok(())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(self.item().is_some_and(|item| item.selected).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.other(Part::Tabs).cast()
    }
}
