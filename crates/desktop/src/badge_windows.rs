//! The Windows `DockBadge`: an overlay icon on the app's taskbar button with the unread number
//! (`ITaskbarList3::SetOverlayIcon`).
//!
//! **Never run on Windows**: the hand check was dropped (user decision of 2026-11-29); this file is
//! compiled with `cargo xwin check`. Everything that does not touch the shell is tested on every OS:
//! the picture (a red disc with the number in a 3×5 pixel font), the text it shows, and what the
//! badge asks of the taskbar, over a fake `Taskbar`.
//!
//! The overlay belongs to a window, so it needs the window's `HWND` (`DockBadge::set` gets it from
//! `Alerts`, which `Desktop` made with the native handle of its window). With no Win32 handle the
//! badge shows nothing and says so once. The number is drawn as one or two digits; a label of more
//! than two characters («100», «999+») shows «99+», since the overlay is a 16 pixel square. The
//! screen reader description carries the whole label.
//!
//! **The button may not exist yet, and may be made again.** The shell sends the window
//! `TaskbarButtonCreated` (a registered message) when the taskbar button first exists and again when
//! Explorer restarts, and an overlay set before it, or on the button before the restart, is gone;
//! `Alerts` sets a label only when it changes. So the badge keeps the current label, subclasses the
//! window to see the message (`SetWindowSubclass`, which needs the Common Controls 6 manifest GPUI
//! embeds) and, on it, makes the taskbar object again (the old one dies with Explorer) and puts the
//! label on the button again. The first overlay is **set at once** and set again on the message,
//! rather than waited for: a message that came before the subclass existed would never come again.
//! The message is let through for an elevated process (`ChangeWindowMessageFilterEx`), which would
//! otherwise not get it from Explorer. The subclass goes with the badge.
//! Nothing here logs a label.

use crate::alerts::DockBadge;
use raw_window_handle::RawWindowHandle;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The side of the icon in pixels: twice the 16 of the overlay at 100 % scale, so it is sharper at
/// 200 %. The shell scales it.
const SIDE: usize = 32;

/// The picture's pixels are B, G, R, A. Every pixel is either fully opaque or all zero, so it does
/// not matter whether the system reads the alpha as premultiplied.
const FILL: [u8; 4] = [0x2F, 0x2F, 0xD3, 0xFF];
const INK: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];

/// The glyph of `c` as five rows of three bits (the left pixel is bit 2); only the digits and «+»
/// are drawn, a label has nothing else.
fn glyph(c: char) -> Option<[u8; 5]> {
    Some(match c {
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b001, 0b001],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '+' => [0b000, 0b010, 0b111, 0b010, 0b000],
        _ => return None,
    })
}

/// What the overlay shows for `label`: up to two characters as they are, anything longer «99+».
fn shown(label: &str) -> String {
    if label.chars().count() <= 2 {
        label.to_owned()
    } else {
        "99+".to_owned()
    }
}

/// The description a screen reader says for the overlay.
fn description(label: &str) -> String {
    format!("Непрочитанных: {label}")
}

/// The icon of `text`: `SIDE` × `SIDE` pixels, row by row from the top, four bytes each. The
/// pixels outside the disc are all zero.
fn render(text: &str) -> Vec<u8> {
    let glyphs: Vec<[u8; 5]> = text.chars().map(|c| glyph(c).unwrap_or([0; 5])).collect();
    // The larger the pixel of the font, the fewer characters fit the disc.
    let scale = match glyphs.len() {
        0 | 1 => 4,
        2 => 3,
        _ => 2,
    };
    // A gap of one font pixel between characters.
    let width = (glyphs.len() * 4).saturating_sub(1) * scale;
    let left = (SIDE - width) / 2;
    let top = (SIDE - 5 * scale) / 2;

    let mut pixels = vec![0u8; SIDE * SIDE * 4];
    let mut put = |x: usize, y: usize, color: [u8; 4]| {
        let at = (y * SIDE + x) * 4;
        pixels[at..at + 4].copy_from_slice(&color);
    };
    let side = SIDE as i32;
    for y in 0..SIDE {
        for x in 0..SIDE {
            // The pixel's centre against the disc, in half pixels (all integers).
            let dx = 2 * x as i32 + 1 - side;
            let dy = 2 * y as i32 + 1 - side;
            if dx * dx + dy * dy <= side * side {
                put(x, y, FILL);
            }
        }
    }
    for (index, rows) in glyphs.iter().enumerate() {
        let origin = left + index * 4 * scale;
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..3 {
                if bits >> (2 - column) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            put(origin + column * scale + dx, top + row * scale + dy, INK);
                        }
                    }
                }
            }
        }
    }
    pixels
}

/// The 1 bit mask that goes with `pixels`: a bit is set where the icon is transparent. Rows are
/// `SIDE` bits, the left pixel the high bit; `SIDE` is a multiple of 16, so a row needs no padding.
fn mask(pixels: &[u8]) -> Vec<u8> {
    let mut bits = vec![0u8; SIDE / 8 * SIDE];
    for y in 0..SIDE {
        for x in 0..SIDE {
            if pixels[(y * SIDE + x) * 4 + 3] == 0 {
                bits[y * (SIDE / 8) + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    bits
}

/// The text of a failed call: the error code only.
#[derive(Debug, PartialEq, Eq)]
struct Failure(String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The overlay icon of a taskbar button, and the shell's word that the button exists.
trait Taskbar {
    /// Shows `overlay` (the picture of `render` and a description) on the button of the window
    /// `window`; `None` removes it.
    fn overlay(&mut self, window: isize, overlay: Option<(&[u8], &str)>) -> Result<(), Failure>;

    /// Makes the shell's taskbar object again: the one made before is dead once Explorer restarted.
    fn reopen(&mut self) -> Result<(), Failure>;

    /// Calls `created`, on the UI thread from the window's message handling, each time the shell
    /// says the taskbar button of `window` was created (`TaskbarButtonCreated`: when it first
    /// exists, and again after Explorer restarted), until `unwatch`. Replaces an earlier watch.
    fn watch(&mut self, window: isize, created: Box<dyn Fn()>) -> Result<(), Failure>;

    /// Ends the watch of `watch`.
    fn unwatch(&mut self);
}

/// The Win32 window handle in `window`, as the number the shell takes.
fn hwnd_of(window: Option<RawWindowHandle>) -> Option<isize> {
    match window? {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

struct State<T> {
    taskbar: T,
    /// The window the badge was last given, and the label it shows on it.
    window: Option<isize>,
    label: Option<String>,
    /// The window `taskbar` watches.
    watched: Option<isize>,
    /// The missing handle was reported.
    reported: bool,
}

impl<T: Taskbar> State<T> {
    /// Puts the current label's overlay (or none) on the current window.
    fn apply(&mut self) {
        let Some(window) = self.window else {
            return;
        };
        let picture = self
            .label
            .as_deref()
            .map(|label| (render(&shown(label)), description(label)));
        let overlay = picture
            .as_ref()
            .map(|(pixels, text)| (pixels.as_slice(), text.as_str()));
        if let Err(failure) = self.taskbar.overlay(window, overlay) {
            tracing::warn!(%failure, "cannot set the taskbar badge");
        }
    }

    /// The shell made the button: the taskbar object may be dead, and the overlay on the new button
    /// is gone. A label that is shown goes on it again; with none there is nothing to put.
    fn button_created(&mut self) {
        if let Err(failure) = self.taskbar.reopen() {
            tracing::warn!(%failure, "cannot make the taskbar object again");
        }
        if self.label.is_some() {
            self.apply();
        }
    }
}

struct Shared<T> {
    state: RefCell<State<T>>,
    /// A `TaskbarButtonCreated` that is not handled yet.
    created: Cell<bool>,
}

impl<T: Taskbar> Shared<T> {
    /// The message came: handled now, or, when a call on the shell is under way and holds the
    /// state (a window message can be dispatched inside one), right after that call.
    fn on_button_created(&self) {
        self.created.set(true);
        if let Ok(mut state) = self.state.try_borrow_mut() {
            self.settle(&mut state);
        }
    }

    fn settle(&self, state: &mut State<T>) {
        while self.created.replace(false) {
            state.button_created();
        }
    }
}

struct Badge<T: Taskbar> {
    shared: Rc<Shared<T>>,
}

impl<T: Taskbar> Badge<T> {
    fn new(taskbar: T) -> Badge<T> {
        Badge {
            shared: Rc::new(Shared {
                state: RefCell::new(State {
                    taskbar,
                    window: None,
                    label: None,
                    watched: None,
                    reported: false,
                }),
                created: Cell::new(false),
            }),
        }
    }
}

impl<T: Taskbar + 'static> DockBadge for Badge<T> {
    fn set(&mut self, window: Option<RawWindowHandle>, label: Option<&str>) {
        let mut state = self.shared.state.borrow_mut();
        let Some(hwnd) = hwnd_of(window) else {
            if !state.reported {
                state.reported = true;
                tracing::warn!("no Win32 window handle: the taskbar badge is not shown");
            }
            return;
        };
        state.window = Some(hwnd);
        state.label = label.map(str::to_owned);
        if state.watched != Some(hwnd) {
            state.watched = Some(hwnd);
            // Weak: the watch is owned by the taskbar object, which the state owns.
            let shared = Rc::downgrade(&self.shared);
            let created = Box::new(move || {
                if let Some(shared) = shared.upgrade() {
                    shared.on_button_created();
                }
            });
            if let Err(failure) = state.taskbar.watch(hwnd, created) {
                tracing::warn!(%failure, "cannot watch for the taskbar button");
            }
        }
        state.apply();
        self.shared.settle(&mut state);
    }
}

impl<T: Taskbar> Drop for Badge<T> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.shared.state.try_borrow_mut() {
            state.watched = None;
            state.taskbar.unwatch();
        }
    }
}

/// The badge of the app's taskbar button, for the `AlertsFactory` of the app. `None` when the
/// shell's taskbar object cannot be made.
#[cfg(windows)]
pub fn badge() -> Option<Box<dyn DockBadge>> {
    match winrt::Shell::open() {
        Ok(shell) => Some(Box::new(Badge::new(shell))),
        Err(failure) => {
            tracing::warn!(%failure, "cannot start the taskbar badge");
            None
        }
    }
}

/// The calls on the shell: the only part that is not tested. Every call is made on the UI thread
/// (GPUI initialises COM there, and the window's messages are handled there).
#[cfg(windows)]
mod winrt {
    use super::{Failure, SIDE, Taskbar, mask};
    use std::sync::LazyLock;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateBitmap, HBITMAP};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ChangeWindowMessageFilterEx, CreateIconIndirect, HICON, ICONINFO, MSGFLT_ALLOW,
        RegisterWindowMessageW, WM_NCDESTROY,
    };
    use windows::core::{BOOL, HSTRING, Owned, PCWSTR, w};

    impl From<windows::core::Error> for Failure {
        /// Only the code: a message could carry text of the system's.
        fn from(error: windows::core::Error) -> Failure {
            Failure(format!("{:#010x}", error.code().0 as u32))
        }
    }

    /// The subclass of a window that sees `TaskbarButtonCreated`: its callback, which the shell
    /// object owns from `watch` to `unwatch`.
    struct Watch {
        window: HWND,
        created: *mut Box<dyn Fn()>,
    }

    pub struct Shell {
        list: ITaskbarList3,
        watch: Option<Watch>,
    }

    fn make_list() -> Result<ITaskbarList3, Failure> {
        // SAFETY: a COM call on the UI thread, which GPUI has initialised for COM.
        let list: ITaskbarList3 =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: `list` is the object just made.
        unsafe { list.HrInit() }?;
        Ok(list)
    }

    impl Shell {
        pub fn open() -> Result<Shell, Failure> {
            Ok(Shell {
                list: make_list()?,
                watch: None,
            })
        }
    }

    /// The id of this subclass on a window: any value, since only this procedure is installed with it.
    const SUBCLASS: usize = 1;

    /// The registered message the shell sends a window when its taskbar button is created.
    fn button_created_message() -> u32 {
        // SAFETY: a plain call with a constant string; the same string gives the same number.
        static MESSAGE: LazyLock<u32> =
            LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
        *MESSAGE
    }

    /// The window procedure laid over the window's own: calls the callback on
    /// `TaskbarButtonCreated` and hands every message on.
    unsafe extern "system" fn subclass_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _subclass: usize,
        data: usize,
    ) -> LRESULT {
        if message == button_created_message() {
            // SAFETY: `data` is the `*mut Box<dyn Fn()>` `watch` passed, alive until the subclass
            // is removed (`unwatch`), and the removal is on this thread.
            let created = unsafe { &*(data as *const Box<dyn Fn()>) };
            // A panic must not unwind through the system's frames.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| created()));
        } else if message == WM_NCDESTROY {
            // The window is going: the subclass goes with it (the callback is freed by `unwatch`).
            // SAFETY: removes this procedure from the window it is called for.
            let _ = unsafe { RemoveWindowSubclass(window, Some(subclass_proc), SUBCLASS) };
        }
        // SAFETY: passes the message this procedure got on to the next one.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    /// An icon from `SIDE` × `SIDE` BGRA pixels; the system copies what it needs, and the handles
    /// are freed when the values go.
    fn icon(pixels: &[u8]) -> Result<Owned<HICON>, Failure> {
        assert_eq!(pixels.len(), SIDE * SIDE * 4, "a whole picture");
        let side = SIDE as i32;
        let bits = mask(pixels);
        // SAFETY: `pixels` has `SIDE * SIDE` 32 bit pixels and `bits` `SIDE` rows of `SIDE` bits
        // (rows of whole 16 bit words), which is what `CreateBitmap` reads for these arguments.
        let (color, transparent) = unsafe {
            (
                CreateBitmap(side, side, 1, 32, Some(pixels.as_ptr().cast())),
                CreateBitmap(side, side, 1, 1, Some(bits.as_ptr().cast())),
            )
        };
        // SAFETY: each is a bitmap just made (or the invalid handle, which is not freed).
        let (color, transparent): (Owned<HBITMAP>, Owned<HBITMAP>) =
            unsafe { (Owned::new(color), Owned::new(transparent)) };
        if color.is_invalid() || transparent.is_invalid() {
            return Err(windows::core::Error::from_win32().into());
        }
        let info = ICONINFO {
            fIcon: BOOL::from(true),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: *transparent,
            hbmColor: *color,
        };
        // SAFETY: `info` holds two live bitmaps of one size; the icon copies them.
        Ok(unsafe { Owned::new(CreateIconIndirect(&info)?) })
    }

    impl Taskbar for Shell {
        fn overlay(
            &mut self,
            window: isize,
            overlay: Option<(&[u8], &str)>,
        ) -> Result<(), Failure> {
            let hwnd = HWND(window as *mut core::ffi::c_void);
            match overlay {
                Some((pixels, description)) => {
                    let icon = icon(pixels)?;
                    let text = HSTRING::from(description);
                    // SAFETY: `hwnd` is the handle of a window of this process, `icon` a live
                    // icon and `text` a string that outlives the call.
                    unsafe { self.list.SetOverlayIcon(hwnd, *icon, &text) }?;
                }
                None => {
                    // SAFETY: as above; no icon and no text removes the overlay.
                    unsafe {
                        self.list
                            .SetOverlayIcon(hwnd, HICON::default(), PCWSTR::null())
                    }?;
                }
            }
            Ok(())
        }

        fn reopen(&mut self) -> Result<(), Failure> {
            self.list = make_list()?;
            Ok(())
        }

        fn watch(&mut self, window: isize, created: Box<dyn Fn()>) -> Result<(), Failure> {
            self.unwatch();
            let hwnd = HWND(window as *mut core::ffi::c_void);
            let message = button_created_message();
            // An elevated process gets no message from a lower-privilege sender (Explorer) unless
            // it allows it. Without that the message is only lost when elevated, so go on.
            // SAFETY: `hwnd` is a window of this process; no filter struct is asked for.
            if let Err(error) =
                unsafe { ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, None) }
            {
                tracing::warn!(
                    failure = %Failure::from(error),
                    "cannot let TaskbarButtonCreated through to the window"
                );
            }
            let created = Box::into_raw(Box::new(created));
            // SAFETY: `hwnd` is a window of this process, made on this thread (the UI thread),
            // and `created` stays alive until `unwatch` removes the subclass that reads it.
            let subclassed =
                unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS, created as usize) };
            if !subclassed.as_bool() {
                // SAFETY: made by `Box::into_raw` above and given to nothing.
                drop(unsafe { Box::from_raw(created) });
                return Err(windows::core::Error::from_win32().into());
            }
            self.watch = Some(Watch {
                window: hwnd,
                created,
            });
            Ok(())
        }

        fn unwatch(&mut self) {
            if let Some(Watch { window, created }) = self.watch.take() {
                // SAFETY: the window procedure of this thread's window. An error means the window
                // is gone, and its subclass was removed at `WM_NCDESTROY`.
                let _ = unsafe { RemoveWindowSubclass(window, Some(subclass_proc), SUBCLASS) };
                // SAFETY: made by `Box::into_raw` in `watch`; the subclass that read it is gone.
                drop(unsafe { Box::from_raw(created) });
            }
        }
    }

    impl Drop for Shell {
        fn drop(&mut self) {
            self.unwatch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{Win32WindowHandle, XlibWindowHandle};
    use std::cell::{Cell, RefCell};
    use std::collections::HashSet;
    use std::num::NonZeroIsize;
    use std::rc::Rc;

    fn win32(hwnd: isize) -> Option<RawWindowHandle> {
        Some(RawWindowHandle::Win32(Win32WindowHandle::new(
            NonZeroIsize::new(hwnd).unwrap(),
        )))
    }

    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * SIDE + x) * 4;
        pixels[at..at + 4].try_into().unwrap()
    }

    fn inside_disc(x: usize, y: usize) -> bool {
        let side = SIDE as i32;
        let dx = 2 * x as i32 + 1 - side;
        let dy = 2 * y as i32 + 1 - side;
        dx * dx + dy * dy <= side * side
    }

    #[test]
    fn the_text_shown_is_the_label_up_to_two_characters_and_99_plus_above() {
        assert_eq!(shown("1"), "1");
        assert_eq!(shown("42"), "42");
        assert_eq!(shown("100"), "99+");
        assert_eq!(shown("999"), "99+");
        assert_eq!(shown("999+"), "99+");
        assert_eq!(description("999+"), "Непрочитанных: 999+");
    }

    #[test]
    fn the_picture_is_a_disc_with_ink_inside_it_and_nothing_else() {
        for text in ["1", "7", "42", "99+", "0", "+"] {
            let pixels = render(text);
            assert_eq!(pixels.len(), SIDE * SIDE * 4);
            let mut ink = 0;
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let got = pixel(&pixels, x, y);
                    if !inside_disc(x, y) {
                        assert_eq!(got, [0; 4], "{text}: ({x}, {y}) is outside the disc");
                    } else {
                        assert!(got == FILL || got == INK, "{text}: ({x}, {y}) is {got:?}");
                        ink += usize::from(got == INK);
                    }
                }
            }
            assert!(ink > 0, "{text} draws ink");
            assert_eq!(pixel(&pixels, 0, 0), [0; 4], "the corner is transparent");
            assert_eq!(
                pixel(&pixels, SIDE / 2, 1),
                FILL,
                "the top of the disc is filled"
            );
        }
    }

    #[test]
    fn every_character_of_a_label_has_its_own_picture() {
        let all: Vec<char> = "0123456789+".chars().collect();
        let pictures: HashSet<Vec<u8>> = all.iter().map(|c| render(&c.to_string())).collect();
        assert_eq!(pictures.len(), all.len());
        // And the disc alone, for a character that has no glyph, differs from all of them.
        assert!(!pictures.contains(&render("x")));
        assert!(glyph('x').is_none());
    }

    #[test]
    fn two_characters_are_centred_and_three_fit_the_disc() {
        // «42» at scale 3: 7 font pixels wide, 21 pixels: columns 5..26.
        let pixels = render("42");
        let columns = |pixels: &[u8]| -> Vec<usize> {
            (0..SIDE)
                .filter(|&x| (0..SIDE).any(|y| pixel(pixels, x, y) == INK))
                .collect()
        };
        let ink = columns(&pixels);
        assert_eq!(ink.first(), Some(&5));
        assert_eq!(ink.last(), Some(&25));
        let three = columns(&render("99+"));
        // 11 font pixels of scale 2: 22 pixels, columns 5..26 as well (a 1 pixel gap included).
        assert_eq!(three.first(), Some(&5));
        assert_eq!(three.last(), Some(&26));
    }

    #[test]
    fn the_mask_is_set_where_the_icon_is_transparent() {
        let pixels = render("7");
        let bits = mask(&pixels);
        assert_eq!(bits.len(), SIDE / 8 * SIDE);
        let set = |x: usize, y: usize| bits[y * (SIDE / 8) + x / 8] & (0x80 >> (x % 8)) != 0;
        for y in 0..SIDE {
            for x in 0..SIDE {
                assert_eq!(set(x, y), pixel(&pixels, x, y)[3] == 0, "({x}, {y})");
            }
        }
        assert!(set(0, 0));
        assert!(!set(SIDE / 2, SIDE / 2));
    }

    /// What the fake shell was asked, in order.
    #[derive(Debug, PartialEq, Eq)]
    enum Event {
        Watch(isize),
        Unwatch,
        Reopen,
        Overlay {
            window: isize,
            overlay: Option<(Vec<u8>, String)>,
        },
    }

    fn overlay_of(window: isize, label: &str) -> Event {
        Event::Overlay {
            window,
            overlay: Some((render(&shown(label)), description(label))),
        }
    }

    type Callback = Box<dyn Fn()>;

    /// What a test sees of the fake shell the badge owns.
    #[derive(Clone, Default)]
    struct Probe {
        events: Rc<RefCell<Vec<Event>>>,
        /// The callback the badge gave the shell: what the window procedure would call.
        created: Rc<RefCell<Option<Callback>>>,
        /// Say «the button was created» inside the next overlay call, as a window message
        /// dispatched while the shell works would.
        during_overlay: Rc<Cell<bool>>,
    }

    impl Probe {
        /// The shell sends `TaskbarButtonCreated`.
        fn button_created(&self) {
            let created = self.created.borrow();
            (created.as_ref().expect("the badge watches the window"))();
        }

        fn take(&self) -> Vec<Event> {
            std::mem::take(&mut *self.events.borrow_mut())
        }
    }

    #[derive(Default)]
    struct Fake {
        probe: Probe,
        fail_overlay: bool,
        fail_reopen: bool,
        fail_watch: bool,
    }

    fn refusal() -> Result<(), Failure> {
        Err(Failure("0x80004005".to_owned()))
    }

    impl Taskbar for Fake {
        fn overlay(
            &mut self,
            window: isize,
            overlay: Option<(&[u8], &str)>,
        ) -> Result<(), Failure> {
            self.probe.events.borrow_mut().push(Event::Overlay {
                window,
                overlay: overlay.map(|(pixels, text)| (pixels.to_vec(), text.to_owned())),
            });
            if self.probe.during_overlay.replace(false) {
                self.probe.button_created();
            }
            if self.fail_overlay { refusal() } else { Ok(()) }
        }

        fn reopen(&mut self) -> Result<(), Failure> {
            self.probe.events.borrow_mut().push(Event::Reopen);
            if self.fail_reopen { refusal() } else { Ok(()) }
        }

        fn watch(&mut self, window: isize, created: Box<dyn Fn()>) -> Result<(), Failure> {
            self.probe.events.borrow_mut().push(Event::Watch(window));
            *self.probe.created.borrow_mut() = Some(created);
            if self.fail_watch { refusal() } else { Ok(()) }
        }

        fn unwatch(&mut self) {
            self.probe.events.borrow_mut().push(Event::Unwatch);
            *self.probe.created.borrow_mut() = None;
        }
    }

    fn badge_of(fake: Fake) -> (Badge<Fake>, Probe) {
        let probe = fake.probe.clone();
        (Badge::new(fake), probe)
    }

    fn badge() -> (Badge<Fake>, Probe) {
        badge_of(Fake::default())
    }

    #[test]
    fn a_label_is_its_picture_on_the_window_it_came_with_and_none_removes_it() {
        let (mut badge, probe) = badge();
        badge.set(win32(7), Some("7"));
        badge.set(win32(7), Some("999+"));
        badge.set(win32(7), None);
        assert_eq!(
            probe.take(),
            [
                Event::Watch(7),
                overlay_of(7, "7"),
                overlay_of(7, "999+"),
                Event::Overlay {
                    window: 7,
                    overlay: None,
                },
            ]
        );
    }

    #[test]
    fn without_a_win32_handle_nothing_is_asked_of_the_taskbar() {
        let (mut badge, probe) = badge();
        badge.set(None, Some("7"));
        badge.set(
            Some(RawWindowHandle::Xlib(XlibWindowHandle::new(5))),
            Some("7"),
        );
        badge.set(None, None);
        assert!(probe.take().is_empty());
        assert!(probe.created.borrow().is_none(), "no window to watch");
        assert!(badge.shared.state.borrow().reported, "said once");
    }

    #[test]
    fn a_refusal_of_the_shell_is_logged_and_the_next_call_is_still_made() {
        let (mut badge, probe) = badge_of(Fake {
            fail_overlay: true,
            ..Fake::default()
        });
        badge.set(win32(7), Some("7"));
        badge.set(win32(7), Some("8"));
        assert_eq!(
            probe.take(),
            [Event::Watch(7), overlay_of(7, "7"), overlay_of(7, "8")]
        );
    }

    #[test]
    fn the_button_being_created_puts_the_current_label_on_it_again() {
        let (mut badge, probe) = badge();
        badge.set(win32(7), Some("7"));
        probe.take();
        // The first message, or the one after Explorer restarted: the taskbar object is made
        // again and the label that is current goes on the button.
        probe.button_created();
        assert_eq!(probe.take(), [Event::Reopen, overlay_of(7, "7")]);
        // A change is the label that is current from then on.
        badge.set(win32(7), Some("8"));
        probe.take();
        probe.button_created();
        assert_eq!(probe.take(), [Event::Reopen, overlay_of(7, "8")]);
    }

    #[test]
    fn with_no_label_the_button_being_created_puts_nothing_on_it() {
        let (mut badge, probe) = badge();
        assert!(
            probe.created.borrow().is_none(),
            "nothing to watch before a window is known"
        );
        badge.set(win32(7), None);
        probe.take();
        probe.button_created();
        assert_eq!(probe.take(), [Event::Reopen]);
        // A label that was cleared is no state either.
        badge.set(win32(7), Some("3"));
        badge.set(win32(7), None);
        probe.take();
        probe.button_created();
        assert_eq!(probe.take(), [Event::Reopen]);
    }

    #[test]
    fn a_message_that_comes_during_a_call_on_the_shell_is_handled_when_the_call_is_done() {
        let (mut badge, probe) = badge();
        badge.set(win32(7), Some("7"));
        probe.take();
        probe.during_overlay.set(true);
        badge.set(win32(7), Some("8"));
        // The overlay call (in which the message arrived), then the message's own work, once.
        assert_eq!(
            probe.take(),
            [overlay_of(7, "8"), Event::Reopen, overlay_of(7, "8")]
        );
        // And it was handled: nothing is left over for the next call.
        badge.set(win32(7), Some("9"));
        assert_eq!(probe.take(), [overlay_of(7, "9")]);
    }

    #[test]
    fn the_window_is_watched_once_per_window_and_the_watch_ends_with_the_badge() {
        let (mut badge, probe) = badge();
        badge.set(win32(7), Some("1"));
        badge.set(win32(7), Some("2"));
        badge.set(win32(9), Some("2"));
        drop(badge);
        assert_eq!(
            probe.take(),
            [
                Event::Watch(7),
                overlay_of(7, "1"),
                overlay_of(7, "2"),
                Event::Watch(9),
                overlay_of(9, "2"),
                Event::Unwatch,
            ]
        );
        assert!(
            probe.created.borrow().is_none(),
            "no callback outlives the badge"
        );
    }

    #[test]
    fn a_refused_watch_or_object_does_not_stop_the_overlay() {
        let (mut badge, probe) = badge_of(Fake {
            fail_watch: true,
            fail_reopen: true,
            ..Fake::default()
        });
        badge.set(win32(7), Some("7"));
        probe.button_created();
        assert_eq!(
            probe.take(),
            [
                Event::Watch(7),
                overlay_of(7, "7"),
                Event::Reopen,
                overlay_of(7, "7"),
            ]
        );
    }
}
