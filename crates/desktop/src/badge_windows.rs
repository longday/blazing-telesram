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
//! Nothing here logs a label.

use crate::alerts::DockBadge;
use raw_window_handle::RawWindowHandle;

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

/// The overlay icon of a taskbar button.
trait Taskbar {
    /// Shows `overlay` (the picture of `render` and a description) on the button of the window
    /// `window`; `None` removes it.
    fn overlay(&mut self, window: isize, overlay: Option<(&[u8], &str)>) -> Result<(), Failure>;
}

/// The Win32 window handle in `window`, as the number the shell takes.
fn hwnd_of(window: Option<RawWindowHandle>) -> Option<isize> {
    match window? {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

struct Badge<T> {
    taskbar: T,
    /// The missing handle was reported.
    reported: bool,
}

impl<T: Taskbar> DockBadge for Badge<T> {
    fn set(&mut self, window: Option<RawWindowHandle>, label: Option<&str>) {
        let Some(hwnd) = hwnd_of(window) else {
            if !self.reported {
                self.reported = true;
                tracing::warn!("no Win32 window handle: the taskbar badge is not shown");
            }
            return;
        };
        let picture = label.map(|label| (render(&shown(label)), description(label)));
        let overlay = picture
            .as_ref()
            .map(|(pixels, text)| (pixels.as_slice(), text.as_str()));
        if let Err(failure) = self.taskbar.overlay(hwnd, overlay) {
            tracing::warn!(%failure, "cannot set the taskbar badge");
        }
    }
}

/// The badge of the app's taskbar button, for the `AlertsFactory` of the app. `None` when the
/// shell's taskbar object cannot be made.
#[cfg(windows)]
pub fn badge() -> Option<Box<dyn DockBadge>> {
    match winrt::Shell::open() {
        Ok(taskbar) => Some(Box::new(Badge {
            taskbar,
            reported: false,
        })),
        Err(failure) => {
            tracing::warn!(%failure, "cannot start the taskbar badge");
            None
        }
    }
}

/// The calls on the shell: the only part that is not tested. Every call is made on the UI thread
/// (GPUI initialises COM there).
#[cfg(windows)]
mod winrt {
    use super::{Failure, SIDE, Taskbar, mask};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateBitmap, HBITMAP};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};
    use windows::core::{BOOL, HSTRING, Owned, PCWSTR};

    impl From<windows::core::Error> for Failure {
        /// Only the code: a message could carry text of the system's.
        fn from(error: windows::core::Error) -> Failure {
            Failure(format!("{:#010x}", error.code().0 as u32))
        }
    }

    pub struct Shell {
        list: ITaskbarList3,
    }

    impl Shell {
        pub fn open() -> Result<Shell, Failure> {
            // SAFETY: a COM call on the UI thread, which GPUI has initialised for COM.
            let list: ITaskbarList3 =
                unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }?;
            // SAFETY: `list` is the object just made.
            unsafe { list.HrInit() }?;
            Ok(Shell { list })
        }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{Win32WindowHandle, XlibWindowHandle};
    use std::cell::RefCell;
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

    /// What the fake taskbar was asked: the window, and the picture and description or the removal.
    #[derive(Debug, PartialEq, Eq)]
    struct Call {
        window: isize,
        overlay: Option<(Vec<u8>, String)>,
    }

    struct Fake {
        calls: Rc<RefCell<Vec<Call>>>,
        fail: bool,
    }

    impl Taskbar for Fake {
        fn overlay(
            &mut self,
            window: isize,
            overlay: Option<(&[u8], &str)>,
        ) -> Result<(), Failure> {
            self.calls.borrow_mut().push(Call {
                window,
                overlay: overlay.map(|(pixels, text)| (pixels.to_vec(), text.to_owned())),
            });
            if self.fail {
                Err(Failure("0x80004005".to_owned()))
            } else {
                Ok(())
            }
        }
    }

    fn badge(fail: bool) -> (Badge<Fake>, Rc<RefCell<Vec<Call>>>) {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let fake = Fake {
            calls: calls.clone(),
            fail,
        };
        (
            Badge {
                taskbar: fake,
                reported: false,
            },
            calls,
        )
    }

    #[test]
    fn a_label_is_its_picture_on_the_window_it_came_with_and_none_removes_it() {
        let (mut badge, calls) = badge(false);
        badge.set(win32(7), Some("7"));
        badge.set(win32(7), Some("999+"));
        badge.set(win32(7), None);
        assert_eq!(
            *calls.borrow(),
            [
                Call {
                    window: 7,
                    overlay: Some((render("7"), "Непрочитанных: 7".to_owned())),
                },
                Call {
                    window: 7,
                    overlay: Some((render("99+"), "Непрочитанных: 999+".to_owned())),
                },
                Call {
                    window: 7,
                    overlay: None,
                },
            ]
        );
    }

    #[test]
    fn without_a_win32_handle_nothing_is_asked_of_the_taskbar() {
        let (mut badge, calls) = badge(false);
        badge.set(None, Some("7"));
        badge.set(
            Some(RawWindowHandle::Xlib(XlibWindowHandle::new(5))),
            Some("7"),
        );
        badge.set(None, None);
        assert!(calls.borrow().is_empty());
        assert!(badge.reported, "said once");
    }

    #[test]
    fn a_refusal_of_the_shell_is_logged_and_the_next_call_is_still_made() {
        let (mut badge, calls) = badge(true);
        badge.set(win32(7), Some("7"));
        badge.set(win32(7), Some("8"));
        assert_eq!(calls.borrow().len(), 2);
    }
}
