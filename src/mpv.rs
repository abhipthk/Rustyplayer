//! Minimal libmpv binding: only the calls the player uses.
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::null;

#[repr(C)]
struct MpvEvent {
    event_id: i32,
    error: i32,
    reply_userdata: u64,
    data: *mut c_void,
}

extern "C" {
    fn mpv_create() -> *mut c_void;
    fn mpv_initialize(h: *mut c_void) -> i32;
    fn mpv_set_option_string(h: *mut c_void, name: *const c_char, data: *const c_char) -> i32;
    fn mpv_command(h: *mut c_void, args: *mut *const c_char) -> i32;
    fn mpv_get_property_string(h: *mut c_void, name: *const c_char) -> *mut c_char;
    fn mpv_set_property_string(h: *mut c_void, name: *const c_char, data: *const c_char) -> i32;
    fn mpv_free(p: *mut c_void);
    fn mpv_wait_event(h: *mut c_void, timeout: f64) -> *mut MpvEvent;
    fn mpv_terminate_destroy(h: *mut c_void);
}

const MPV_EVENT_SHUTDOWN: i32 = 1;

/// Options tuned for speed: GPU decoding, big read-ahead cache, instant window.
const OPTIONS: &[(&str, &str)] = &[
    ("vo", "gpu-next"),
    ("hwdec", "auto"),
    ("cache", "yes"),
    ("demuxer-max-bytes", "1GiB"),
    ("demuxer-readahead-secs", "60"),
    ("force-window", "yes"),
    ("idle", "yes"),
    ("keep-open", "yes"),
    ("osc", "yes"),
    ("script-opts", "osc-visibility=never"), // our bar in windowed mode; OSC only in fullscreen
    ("input-default-bindings", "yes"),
    ("input-vo-keyboard", "yes"),
    ("sub-auto", "fuzzy"),
    ("audio-file-auto", "fuzzy"),
    ("resume-playback", "yes"),
    ("save-position-on-quit", "yes"),
    ("screenshot-directory", "~~desktop/"),
    ("ytdl", "yes"),
    ("volume-max", "200"),
];

/// YouTube-style shortcuts. Bound inside mpv (video focused); the browser forwards keys here too.
const KEYS: &[(&str, &str)] = &[
    ("SPACE", "cycle pause"),
    ("k", "cycle pause"),
    ("j", "seek -10"),
    ("l", "seek 10"),
    ("LEFT", "seek -5"),
    ("RIGHT", "seek 5"),
    ("UP", "add volume 5"),
    ("DOWN", "add volume -5"),
    ("m", "cycle mute"),
    ("f", "cycle fullscreen"),
    ("ESC", "set fullscreen no"),
    ("c", "cycle sub-visibility"),
    ("+", "add sub-scale 0.1"),
    ("-", "add sub-scale -0.1"),
    ("HOME", "seek 0 absolute"),
    ("END", "seek 100 absolute-percent"),
    ("N", "playlist-next"),
    ("P", "playlist-prev"),
    (">", "add speed 0.25"),
    ("<", "add speed -0.25"),
    (".", "frame-step"),
    (",", "frame-back-step"),
    ("MBTN_LEFT", "cycle pause"),
    ("MBTN_LEFT_DBL", "cycle fullscreen"),
    ("WHEEL_UP", "add volume 5"),
    ("WHEEL_DOWN", "add volume -5"),
    ("q", "ignore"), // mpv's quit would close the player
    ("Q", "ignore"),
];

fn cs(s: &str) -> CString {
    CString::new(s).unwrap_or_default()
}

pub struct Mpv(*mut c_void);

impl Mpv {
    /// `wid`: window to render into (the in-app video area).
    pub fn new(wid: isize) -> Option<Self> {
        let h = unsafe { mpv_create() };
        if h.is_null() {
            return None;
        }
        let m = Mpv(h);
        let wid = wid.to_string();
        for (k, v) in OPTIONS.iter().chain([("wid", wid.as_str())].iter()) {
            let (k, v) = (cs(k), cs(v));
            unsafe { mpv_set_option_string(h, k.as_ptr(), v.as_ptr()) };
        }
        if unsafe { mpv_initialize(h) } < 0 {
            return None;
        }
        for (key, cmd) in KEYS {
            m.cmd(&["keybind", key, cmd]);
        }
        for d in 0..10 {
            m.cmd(&["keybind", &d.to_string(), &format!("seek {} absolute-percent", d * 10)]);
        }
        Some(m)
    }

    pub fn cmd(&self, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| cs(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(null());
        unsafe { mpv_command(self.0, ptrs.as_mut_ptr()) };
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let n = cs(name);
        let p = unsafe { mpv_get_property_string(self.0, n.as_ptr()) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { mpv_free(p as *mut c_void) };
        Some(s)
    }

    pub fn getf(&self, name: &str) -> f64 {
        self.get(name).and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }

    pub fn set(&self, name: &str, val: &str) {
        let (n, v) = (cs(name), cs(val));
        unsafe { mpv_set_property_string(self.0, n.as_ptr(), v.as_ptr()) };
    }

    /// Drains the event queue; false once the user closed the video window.
    pub fn alive(&self) -> bool {
        loop {
            let e = unsafe { &*mpv_wait_event(self.0, 0.0) };
            match e.event_id {
                0 => return true,
                MPV_EVENT_SHUTDOWN => return false,
                _ => {}
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        self.cmd(&["write-watch-later-config"]);
        unsafe { mpv_terminate_destroy(self.0) };
    }
}
