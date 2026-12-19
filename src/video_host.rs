//! A black Win32 child window inside the main window; libmpv renders into it via `wid`.
use std::ffi::c_void;
use std::ptr::null_mut;

type Hwnd = *mut c_void;
type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

#[repr(C)]
struct WndClassW {
    style: u32,
    wnd_proc: WndProc,
    cls_extra: i32,
    wnd_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WndClassW) -> u16;
    fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn CreateWindowExW(ex: u32, cls: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                       parent: Hwnd, menu: *mut c_void, inst: *mut c_void, param: *mut c_void) -> Hwnd;
    fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
    fn GetWindowLongPtrW(h: Hwnd, idx: i32) -> isize;
    fn SetWindowLongPtrW(h: Hwnd, idx: i32, v: isize) -> isize;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(i: i32) -> *mut c_void;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(n: *const u16) -> *mut c_void;
}

const GWL_STYLE: i32 = -16;
const WS_CHILD: u32 = 0x4000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_SHOWWINDOW: u32 = 0x40;
const SW_HIDE: i32 = 0;
const BLACK_BRUSH: i32 = 4;

pub struct VideoHost {
    hwnd: Hwnd,
    last: Option<[i32; 4]>,
}

impl VideoHost {
    pub fn new(parent: isize) -> Option<Self> {
        let class: Vec<u16> = "RustyPlayerVideo\0".encode_utf16().collect();
        unsafe {
            let parent = parent as Hwnd;
            // Keep the GL surface from painting over the video.
            let style = GetWindowLongPtrW(parent, GWL_STYLE);
            SetWindowLongPtrW(parent, GWL_STYLE, style | WS_CLIPCHILDREN as isize);
            let inst = GetModuleHandleW(std::ptr::null());
            let wc = WndClassW {
                style: 0,
                wnd_proc: DefWindowProcW,
                cls_extra: 0,
                wnd_extra: 0,
                instance: inst,
                icon: null_mut(),
                cursor: null_mut(),
                background: GetStockObject(BLACK_BRUSH),
                menu_name: std::ptr::null(),
                class_name: class.as_ptr(),
            };
            RegisterClassW(&wc); // fails harmlessly if already registered
            let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                                       0, 0, 1, 1, parent, null_mut(), inst, null_mut());
            (!hwnd.is_null()).then_some(VideoHost { hwnd, last: None })
        }
    }

    pub fn wid(&self) -> isize {
        self.hwnd as isize
    }

    /// Moves the video to `r` = [x, y, w, h] in physical client pixels, or hides it.
    pub fn place(&mut self, r: Option<[i32; 4]>) {
        if r == self.last {
            return;
        }
        unsafe {
            match r {
                Some([x, y, w, h]) => {
                    SetWindowPos(self.hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                None => {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
        self.last = r;
    }
}
