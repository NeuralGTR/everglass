//! The layouts that Windows 11 shows while the mouse rests on the button for maximizing, also for a button that the app draws.
//! Windows asks the window what is under the mouse, and shows them where that is such a button. From then on it takes the mouse
//! there for one on the frame, so what it does has to be told to the app from here.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    HTMAXBUTTON, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE,
};

/// What the mouse does on the button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnButton {
    /// It is here, in pixels from the upper left corner of the window's inside.
    At(i32, i32),
    /// The main button went down.
    Down,
    /// It was let go.
    Up,
    /// The mouse left the window.
    Gone,
}

/// The button of one window.
struct Button {
    /// Left, top, right and bottom, in pixels from the upper left corner of the window's inside.
    place: Cell<Option<[i32; 4]>>,
    origin: Box<dyn Fn() -> Option<(i32, i32)>>,
    tell: Box<dyn Fn(OnButton)>,
}

thread_local! {
    /// By the number of their window. All of them are of this thread, as their windows are.
    static ALL: RefCell<Vec<(usize, Rc<Button>)>> = const { RefCell::new(Vec::new()) };
}

/// Shows the layouts on a button of this window until it is dropped.
pub struct Layouts<W: HasWindowHandle> {
    hwnd: HWND,
    button: Rc<Button>,
    /// So that the window can't go first.
    _window: W,
}

impl<W: HasWindowHandle> Layouts<W> {
    /// `origin` says where the upper left corner of the window's inside is on the screen. `tell` is called while Windows waits, so
    /// it only passes on what it gets. None when the window isn't one of this thread, or Windows refuses.
    pub fn new(window: W, origin: impl Fn() -> Option<(i32, i32)> + 'static, tell: impl Fn(OnButton) + 'static) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = window.window_handle().ok()?.as_raw() else { return None };
        let hwnd = HWND(raw.hwnd.get() as *mut _);
        let button = Rc::new(Button { place: Cell::new(None), origin: Box::new(origin), tell: Box::new(tell) });
        ALL.with_borrow_mut(|all| all.push((raw.hwnd.get() as usize, button.clone())));
        // Made before the call, so that whatever happens the entry goes again.
        let this = Self { hwnd, button, _window: window };
        // SAFETY: `window` promises a valid window of this thread, and is kept in here for as long as `asked` may be called for
        // it. `asked` has the signature that is wanted, and is there as long as the program. It gets no pointer from here.
        #[allow(unsafe_code)]
        let taken = unsafe { SetWindowSubclass(hwnd, Some(asked), NUMBER, 0) };
        taken.as_bool().then_some(this)
    }

    /// Where the button is: left, top, right and bottom, in pixels from the upper left corner of the window's inside. None while
    /// there is none.
    pub fn place(&self, button: Option<[i32; 4]>) {
        self.button.place.set(button);
    }
}

impl<W: HasWindowHandle> Drop for Layouts<W> {
    fn drop(&mut self) {
        // SAFETY: The window is still there, as `_window` is dropped after this. It is one of this thread, which this never
        // leaves, as `HWND` can't be sent. When it was never set, Windows only says no.
        #[allow(unsafe_code)]
        let _ = unsafe { RemoveWindowSubclass(self.hwnd, Some(asked), NUMBER) };
        // At the end of the thread the list may be gone already.
        let _ = ALL.try_with(|all| all.borrow_mut().retain(|(_, b)| !Rc::ptr_eq(b, &self.button)));
    }
}

/// Tells this from what others add to the window.
const NUMBER: usize = 0x4547;

/// Windows calls this with every message for the window.
extern "system" fn asked(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    // Nothing that goes wrong in here may reach Windows. Then it is as if this weren't there.
    let answer = catch_unwind(AssertUnwindSafe(|| {
        // The list isn't held while the button is asked.
        let button = ALL.try_with(|all| all.try_borrow().ok()?.iter().find(|a| a.0 == hwnd.0 as usize).map(|a| a.1.clone())).ok()??;
        button.answer(message, w.0, l.0)
    }));
    if let Ok(Some(answer)) = answer {
        return LRESULT(answer);
    }
    // SAFETY: Windows called this for a subclass of this window, on its thread, and these are the values it gave.
    #[allow(unsafe_code)]
    unsafe {
        DefSubclassProc(hwnd, message, w, l)
    }
}

impl Button {
    /// None for what goes on to the window as ever.
    fn answer(&self, message: u32, w: usize, l: isize) -> Option<isize> {
        // Two numbers with a sign in one: a screen can be left of the main one.
        let at = || {
            let (x, y) = (self.origin)()?;
            Some((i32::from(l as i16) - x, i32::from((l >> 16) as i16) - y))
        };
        let ours = w == HTMAXBUTTON as usize;
        match message {
            WM_NCHITTEST => {
                let [left, top, right, bottom] = self.place.get()?;
                let (x, y) = at()?;
                ((left..right).contains(&x) && (top..bottom).contains(&y)).then_some(HTMAXBUTTON as isize)
            }
            WM_NCMOUSEMOVE if ours => {
                let (x, y) = at()?;
                (self.tell)(OnButton::At(x, y));
                None
            }
            WM_NCMOUSELEAVE => {
                (self.tell)(OnButton::Gone);
                None
            }
            // Windows would draw a button of its own while it is held.
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if ours => {
                (self.tell)(OnButton::Down);
                Some(0)
            }
            WM_NCLBUTTONUP if ours => {
                (self.tell)(OnButton::Up);
                Some(0)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i16, y: i16) -> isize {
        ((i32::from(y) << 16) | i32::from(x as u16)) as isize
    }

    #[test]
    fn the_mouse_on_the_button_is_told_and_all_else_goes_on() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let to = told.clone();
        // On a screen left of the main one.
        let tell = move |o| to.borrow_mut().push(o);
        let b = Button { place: Cell::new(None), origin: Box::new(|| Some((-800, -50))), tell: Box::new(tell) };
        let (on, max) = (at(-740, -30), HTMAXBUTTON as usize);
        assert_eq!(b.answer(WM_NCHITTEST, 0, on), None, "there is no button yet");
        b.place.set(Some([50, 0, 100, 48]));
        assert_eq!(b.answer(WM_NCHITTEST, 0, on), Some(9));
        assert_eq!(b.answer(WM_NCHITTEST, 0, at(-700, -30)), None);
        assert_eq!(b.answer(WM_NCHITTEST, 0, at(-740, -2)), None);
        assert_eq!(b.answer(WM_NCMOUSEMOVE, max, on), None);
        assert_eq!(b.answer(WM_NCLBUTTONDOWN, max, on), Some(0));
        assert_eq!(b.answer(WM_NCLBUTTONUP, max, on), Some(0));
        // On the frame, such as the title.
        assert_eq!(b.answer(WM_NCLBUTTONDOWN, 2, on), None);
        assert_eq!(b.answer(WM_NCMOUSELEAVE, 0, 0), None);
        assert_eq!(*told.borrow(), [OnButton::At(60, 20), OnButton::Down, OnButton::Up, OnButton::Gone]);
    }
}
