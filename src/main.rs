#![windows_subsystem = "windows"]
mod mpv;
mod video_host;

use eframe::egui::{self, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Key, RichText, Rounding, Sense, Stroke};
use mpv::Mpv;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use video_host::VideoHost;

const ICON: &[u8] = include_bytes!("../assets/icon_64.rgba");

// Theme
const BG: Color32 = Color32::from_rgb(15, 17, 21);
const PANEL: Color32 = Color32::from_rgb(22, 25, 31);
const RAISED: Color32 = Color32::from_rgb(34, 38, 47);
const HOVER: Color32 = Color32::from_rgb(44, 49, 60);
const TEXT: Color32 = Color32::from_rgb(230, 232, 236);
const MUTED: Color32 = Color32::from_rgb(140, 146, 158);
const ACCENT: Color32 = Color32::from_rgb(30, 136, 255); // neon blue, matches the icon
const FOLDER: Color32 = Color32::from_rgb(245, 192, 74);
const AUDIO: Color32 = Color32::from_rgb(80, 200, 190);

const VIDEO_EXT: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "ogv",
    "vob", "rm", "rmvb", "divx", "f4v", "asf", "y4m", "mxf", "m3u", "m3u8", "pls", "cue", "iso",
];
const AUDIO_EXT: &[&str] = &[
    "mp3", "flac", "wav", "aac", "m4a", "ogg", "opus", "wma", "alac", "aiff", "aif", "ape", "mka", "ac3", "dts",
    "amr", "mid", "midi", "wv",
];
const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp", "avif", "heic"];
const SUB_EXT: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Dir,
    Video,
    Audio,
    Image,
    Sub,
    Other,
}

impl Kind {
    fn of(p: &Path) -> Kind {
        let e = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let has = |l: &[&str]| l.contains(&e.as_str());
        if has(VIDEO_EXT) {
            Kind::Video
        } else if has(AUDIO_EXT) {
            Kind::Audio
        } else if has(IMAGE_EXT) {
            Kind::Image
        } else if has(SUB_EXT) {
            Kind::Sub
        } else {
            Kind::Other
        }
    }
    fn playable(self) -> bool {
        matches!(self, Kind::Video | Kind::Audio | Kind::Image)
    }
    fn icon(self) -> (&'static str, Color32) {
        match self {
            Kind::Dir => ("📁", FOLDER),
            Kind::Video => ("🎞", ACCENT),
            Kind::Audio => ("🎵", AUDIO),
            Kind::Image => ("🖼", Color32::from_rgb(150, 160, 255)),
            Kind::Sub => ("💬", MUTED),
            Kind::Other => ("📄", Color32::from_rgb(90, 95, 105)),
        }
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    kind: Kind,
    size: u64,
}

/// Folders first, then files, case-insensitive by name.
fn list_dir(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut v: Vec<Entry> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| {
            let path = e.path();
            let ft = e.file_type().ok();
            let is_dir = ft.is_some_and(|t| t.is_dir() || (t.is_symlink() && path.is_dir()));
            Entry {
                name: e.file_name().to_string_lossy().into_owned(),
                kind: if is_dir { Kind::Dir } else { Kind::of(&path) },
                size: if is_dir { 0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) },
                path,
            }
        })
        .collect();
    v.sort_by_cached_key(|e| (e.kind != Kind::Dir, e.name.to_lowercase()));
    Ok(v)
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn fmt_size(b: u64) -> String {
    match b {
        0 => String::new(),
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", (b + 1023) / 1024),
    }
}

const SHORTCUT_HELP: &[(&str, &str)] = &[
    ("Space / K", "Play / pause"),
    ("J / L", "Back / forward 10 s"),
    ("← / →", "Back / forward 5 s"),
    ("↑ / ↓", "Volume up / down"),
    ("M", "Mute"),
    ("F", "Full screen (Esc exits)"),
    ("C", "Subtitles on / off"),
    ("+ / −", "Subtitle size"),
    ("0 – 9", "Jump to 0% – 90%"),
    ("Home / End", "Start / end"),
    ("Shift+N / P", "Next / previous file"),
    ("Shift+> / <", "Faster / slower"),
    (". / ,", "Next / previous frame"),
    ("/", "Search files"),
    ("Click / double-click", "Pause / full screen"),
];

/// Maps an egui key to mpv's key name so browser-focused keys hit the same bindings.
fn mpv_key(key: Key, shift: bool) -> Option<String> {
    let s = match key {
        Key::Space => "SPACE",
        Key::ArrowLeft => "LEFT",
        Key::ArrowRight => "RIGHT",
        Key::ArrowUp => "UP",
        Key::ArrowDown => "DOWN",
        Key::Home => "HOME",
        Key::End => "END",
        Key::Escape => "ESC",
        Key::Comma => if shift { "<" } else { "," },
        Key::Period => if shift { ">" } else { "." },
        Key::Plus => "+",
        Key::Equals if shift => "+",
        Key::Minus => "-",
        _ => {
            let n = key.name();
            let c = n.chars().next()?;
            if n.len() != 1 || !c.is_ascii_alphanumeric() {
                return None;
            }
            return Some(if shift { n.to_ascii_uppercase() } else { n.to_ascii_lowercase() });
        }
    };
    Some(s.to_string())
}

fn state_file() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("APPDATA")?).join("RustyPlayer");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("last_dir.txt"))
}

fn apply_theme(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Fallback fonts so Hindi file names and media symbols render.
    for (name, file) in [("nirmala", "Nirmala.ttf"), ("symbols", "seguisym.ttf")] {
        if let Ok(bytes) = std::fs::read(format!("C:/Windows/Fonts/{file}")) {
            fonts.font_data.insert(name.into(), FontData::from_owned(bytes));
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.into());
            }
        }
    }
    ctx.set_fonts(fonts);

    let mut s = (*ctx.style()).clone();
    s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
    s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.5));
    s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
    s.spacing.item_spacing = vec2(8.0, 6.0);
    s.spacing.button_padding = vec2(10.0, 6.0);
    s.spacing.interact_size.y = 30.0;
    let v = &mut s.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0f32, Color32::WHITE);
    v.window_rounding = Rounding::same(10.0);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0f32, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0f32, RAISED);
    for (w, fill) in [
        (&mut v.widgets.inactive, RAISED),
        (&mut v.widgets.hovered, HOVER),
        (&mut v.widgets.active, ACCENT),
        (&mut v.widgets.open, HOVER),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::NONE;
        w.rounding = Rounding::same(8.0);
        w.fg_stroke = Stroke::new(1.0f32, TEXT);
        w.expansion = 0.0;
    }
    ctx.set_style(s);
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title.to_uppercase()).size(11.5).color(MUTED).strong());
}

struct App {
    dir: PathBuf,
    entries: Vec<Entry>,
    view: Vec<usize>,
    filter: String,
    media_only: bool,
    sel: usize,
    scroll_to_sel: bool,
    err: Option<String>,
    places: Vec<(String, PathBuf)>,
    url: String,
    logo: egui::TextureHandle,
    host: Option<VideoHost>,
    mpv: Option<Mpv>,
    fullscreen: bool,
    show_options: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext, start: PathBuf) -> Self {
        apply_theme(&cc.egui_ctx);
        let host = cc
            .window_handle()
            .ok()
            .and_then(|h| match h.as_raw() {
                RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                _ => None,
            })
            .and_then(VideoHost::new);

        let mut places = vec![];
        if let Some(h) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            for (label, sub) in [("Home", ""), ("Videos", "Videos"), ("Music", "Music"), ("Downloads", "Downloads"), ("Desktop", "Desktop")] {
                places.push((label.to_string(), h.join(sub)));
            }
        }
        for c in b'C'..=b'Z' {
            let d = format!("{}:\\", c as char);
            if Path::new(&d).exists() {
                places.push((format!("{}:", c as char), PathBuf::from(d)));
            }
        }
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], ICON),
            egui::TextureOptions::LINEAR,
        );
        let mut app = App {
            dir: PathBuf::new(),
            entries: vec![],
            view: vec![],
            filter: String::new(),
            media_only: false,
            sel: 0,
            scroll_to_sel: false,
            err: None,
            places,
            url: String::new(),
            logo,
            host,
            mpv: None,
            fullscreen: false,
            show_options: false,
        };
        app.cd(start);
        app
    }

    fn cd(&mut self, dir: PathBuf) {
        match list_dir(&dir) {
            Ok(e) => {
                self.entries = e;
                self.dir = dir;
                self.filter.clear();
                self.sel = 0;
                self.err = None;
                self.refilter();
                if let Some(f) = state_file() {
                    let _ = std::fs::write(f, self.dir.to_string_lossy().as_bytes());
                }
            }
            Err(e) => self.err = Some(format!("Can't open {}: {e}", dir.display())),
        }
    }

    fn refilter(&mut self) {
        let f = self.filter.to_lowercase();
        self.view = (0..self.entries.len())
            .filter(|&i| {
                let e = &self.entries[i];
                (!self.media_only || e.kind == Kind::Dir || e.kind.playable())
                    && (f.is_empty() || e.name.to_lowercase().contains(&f))
            })
            .collect();
        self.sel = self.sel.min(self.view.len().saturating_sub(1));
    }

    fn player(&mut self) -> Option<&Mpv> {
        if self.mpv.is_none() {
            self.mpv = self.host.as_ref().and_then(|h| Mpv::new(h.wid()));
            if self.mpv.is_none() {
                self.err = Some("Could not start the player (is libmpv-2.dll next to RustyPlayer.exe?)".into());
            }
        }
        self.mpv.as_ref()
    }

    fn open(&mut self, i: usize) {
        let e = &self.entries[i];
        match e.kind {
            Kind::Dir => return self.cd(e.path.clone()),
            Kind::Sub => {
                let p = e.path.to_string_lossy().into_owned();
                if let Some(m) = &self.mpv {
                    m.cmd(&["sub-add", &p, "select"]);
                }
                return;
            }
            Kind::Other => return,
            _ => {}
        }
        // Playlist = every playable file in this folder, starting at the clicked one.
        let files: Vec<String> = self
            .entries
            .iter()
            .filter(|e| e.kind.playable())
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect();
        let target = e.path.to_string_lossy().into_owned();
        let pos = files.iter().position(|f| *f == target).unwrap_or(0);
        let Some(m) = self.player() else { return };
        m.cmd(&["write-watch-later-config"]);
        m.cmd(&["loadfile", &target, "replace"]);
        for f in &files[pos + 1..] {
            m.cmd(&["loadfile", f, "append"]);
        }
        for (k, f) in files[..pos].iter().enumerate() {
            m.cmd(&["loadfile", f, "insert-at", &k.to_string()]);
        }
        m.set("pause", "no");
    }

    fn open_url(&mut self) {
        let u = self.url.trim().to_string();
        if !u.is_empty() {
            if let Some(m) = self.player() {
                m.cmd(&["loadfile", &u, "replace"]);
                m.set("pause", "no");
            }
        }
    }

    fn up(&mut self) {
        if let Some(p) = self.dir.parent() {
            self.cd(p.to_path_buf());
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let filter_id = egui::Id::new("filter");
        let focused = ctx.memory(|m| m.focused());
        let k = |key| ctx.input(|i| i.key_pressed(key));
        if (focused.is_none() && k(Key::Slash)) || ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            ctx.memory_mut(|m| m.request_focus(filter_id)); // "/" focuses search, like YouTube
            return;
        }
        let searching = focused == Some(filter_id);
        if focused.is_some() && !searching {
            return; // typing in a link box
        }
        if searching && k(Key::Escape) {
            ctx.memory_mut(|m| m.surrender_focus(filter_id));
            return;
        }
        let n = self.view.len();
        if k(Key::Enter) && n > 0 {
            return self.open(self.view[self.sel]);
        }
        if k(Key::Backspace) && self.filter.is_empty() {
            return self.up();
        }
        match &self.mpv {
            // Not searching and something is loaded: keys control playback.
            Some(m) if !searching => {
                let keys: Vec<(Key, egui::Modifiers)> = ctx.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                            _ => None,
                        })
                        .collect()
                });
                for (key, mods) in keys {
                    if !mods.ctrl && !mods.alt {
                        if let Some(name) = mpv_key(key, mods.shift) {
                            m.cmd(&["keypress", &name]);
                        }
                    }
                }
            }
            _ => {
                for (key, d) in [(Key::ArrowDown, 1isize), (Key::ArrowUp, -1), (Key::PageDown, 15), (Key::PageUp, -15)] {
                    if k(key) && n > 0 {
                        self.sel = (self.sel as isize + d).clamp(0, n as isize - 1) as usize;
                        self.scroll_to_sel = true;
                    }
                }
            }
        }
    }

    fn browser(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), vec2(26.0, 26.0)));
            ui.label(RichText::new("RustyPlayer").size(19.0).strong().color(TEXT));
        });
        ui.add_space(6.0);

        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (label, p) in &self.places {
                let on = self.dir == *p;
                let b = egui::Button::new(RichText::new(label).size(13.0).color(if on { Color32::WHITE } else { TEXT }))
                    .fill(if on { ACCENT } else { RAISED })
                    .rounding(Rounding::same(14.0));
                if ui.add(b).clicked() {
                    go = Some(p.clone());
                }
            }
        });
        if let Some(p) = go {
            self.cd(p);
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let back = ui.add_enabled(self.dir.parent().is_some(), egui::Button::new("⬅").min_size(vec2(34.0, 30.0)));
            if back.on_hover_text("Go up one folder (Backspace)").clicked() {
                self.up();
            }
            let name = self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.dir.to_string_lossy().into_owned());
            ui.vertical(|ui| {
                ui.label(RichText::new(name).strong().size(15.0));
                ui.label(RichText::new(self.dir.to_string_lossy()).small().color(MUTED));
            });
        });
        ui.add_space(4.0);

        let r = ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .id(egui::Id::new("filter"))
                .hint_text("🔍  Search in this folder   ( / )")
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 7.0)),
        );
        if r.changed() {
            self.sel = 0;
            self.refilter();
        }
        ui.horizontal(|ui| {
            if ui.checkbox(&mut self.media_only, "Show only videos, music & photos").changed() {
                self.refilter();
            }
        });
        if let Some(e) = &self.err {
            ui.colored_label(Color32::from_rgb(255, 120, 120), e);
        }
        ui.add_space(4.0);

        let row_h = 32.0;
        let mut clicked = None;
        let mut opened = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, self.view.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for vi in range {
                let e = &self.entries[self.view[vi]];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                let sel = vi == self.sel;
                let bg = if sel { ACCENT.gamma_multiply(0.28) } else if r.hovered() { RAISED } else { Color32::TRANSPARENT };
                let p = ui.painter();
                p.rect_filled(rect.shrink2(vec2(0.0, 1.0)), 7.0, bg);
                let (icon, col) = e.kind.icon();
                p.text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, icon, FontId::proportional(16.0), col);
                let size = fmt_size(e.size);
                let name_clip = egui::Rect::from_min_max(rect.min + vec2(36.0, 0.0), rect.max - vec2(if size.is_empty() { 8.0 } else { 72.0 }, 0.0));
                let tc = if e.kind == Kind::Other { MUTED } else { TEXT };
                p.with_clip_rect(name_clip).text(name_clip.left_center(), Align2::LEFT_CENTER, &e.name, FontId::proportional(14.0), tc);
                p.text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, size, FontId::proportional(12.0), MUTED);
                if sel && self.scroll_to_sel {
                    r.scroll_to_me(None);
                }
                if r.clicked() {
                    clicked = Some(vi);
                }
                if r.double_clicked() {
                    opened = Some(self.view[vi]);
                }
            }
        });
        self.scroll_to_sel = false;
        if let Some(vi) = clicked {
            self.sel = vi;
        }
        if let Some(i) = opened {
            self.open(i);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let Some(m) = &self.mpv else { return };
        let dur = m.getf("duration");
        let mut pos = m.getf("time-pos");
        let paused = m.get("pause").as_deref() == Some("yes");

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(fmt_time(pos)).monospace().color(MUTED));
            ui.spacing_mut().slider_width = (ui.available_width() - 64.0).max(60.0);
            let r = ui.add(egui::Slider::new(&mut pos, 0.0..=dur.max(0.1)).show_value(false).trailing_fill(true));
            if r.changed() {
                m.cmd(&["seek", &pos.to_string(), "absolute+keyframes"]);
            }
            if r.drag_stopped() {
                m.cmd(&["seek", &pos.to_string(), "absolute+exact"]);
            }
            ui.label(RichText::new(fmt_time(dur)).monospace().color(MUTED));
        });

        ui.horizontal(|ui| {
            let icon_btn = |ui: &mut egui::Ui, t: &str| ui.add(egui::Button::new(RichText::new(t).size(17.0)).min_size(vec2(40.0, 36.0)));
            if icon_btn(ui, "⏮").clicked() {
                m.cmd(&["playlist-prev"]);
            }
            if icon_btn(ui, "↺ 10").clicked() {
                m.cmd(&["seek", "-10"]);
            }
            let play = egui::Button::new(RichText::new(if paused { "▶" } else { "⏸" }).size(20.0).color(Color32::WHITE))
                .fill(ACCENT)
                .min_size(vec2(52.0, 40.0))
                .rounding(Rounding::same(20.0));
            if ui.add(play).clicked() {
                m.cmd(&["cycle", "pause"]);
            }
            if icon_btn(ui, "10 ↻").clicked() {
                m.cmd(&["seek", "10"]);
            }
            if icon_btn(ui, "⏭").clicked() {
                m.cmd(&["playlist-next"]);
            }
            ui.add_space(10.0);

            let muted = m.get("mute").as_deref() == Some("yes");
            if icon_btn(ui, if muted { "🔇" } else { "🔊" }).clicked() {
                m.cmd(&["cycle", "mute"]);
            }
            let mut vol = m.getf("volume");
            ui.spacing_mut().slider_width = 110.0;
            if ui.add(egui::Slider::new(&mut vol, 0.0..=150.0).show_value(false).trailing_fill(true)).changed() {
                m.set("volume", &format!("{vol:.0}"));
                m.set("mute", "no");
            }
            ui.label(RichText::new(format!("{vol:.0}%")).color(MUTED).small());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("⛶  Full screen").min_size(vec2(0.0, 36.0))).clicked() {
                    m.cmd(&["cycle", "fullscreen"]);
                }
                let opt = egui::Button::new("⚙  Options").min_size(vec2(0.0, 36.0)).selected(self.show_options);
                if ui.add(opt).clicked() {
                    self.show_options = !self.show_options;
                }
                let title = m.get("media-title").unwrap_or_default();
                let n = m.get("playlist-count").unwrap_or_default();
                let i = m.getf("playlist-pos") as i64 + 1;
                ui.add(egui::Label::new(RichText::new(format!("{title}   ({i} of {n})")).color(MUTED)).truncate());
            });
        });
        ui.add_space(6.0);
    }

    fn options(&mut self, ui: &mut egui::Ui) {
        let Some(m) = &self.mpv else { return };
        let (url, show) = (&mut self.url, &mut self.show_options);
        let mut go = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Options").size(17.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("✕").clicked() {
                        *show = false;
                    }
                });
            });

            section(ui, "Playback speed");
            let speed = m.getf("speed");
            ui.horizontal_wrapped(|ui| {
                for s in [0.5, 0.75, 1.0, 1.25, 1.5, 2.0] {
                    if ui.selectable_label((speed - s).abs() < 0.01, format!("{s}×")).clicked() {
                        m.set("speed", &s.to_string());
                    }
                }
            });

            for (kind, prop, title) in [("audio", "aid", "Audio language"), ("sub", "sid", "Subtitles")] {
                section(ui, title);
                let cur = m.get(prop).unwrap_or_else(|| "no".into());
                if kind == "sub" && ui.selectable_label(cur == "no", "Off").clicked() {
                    m.set(prop, "no");
                }
                let count = m.getf("track-list/count") as usize;
                let mut any = false;
                for i in 0..count {
                    if m.get(&format!("track-list/{i}/type")).as_deref() != Some(kind) {
                        continue;
                    }
                    any = true;
                    let id = m.get(&format!("track-list/{i}/id")).unwrap_or_default();
                    let lang = m.get(&format!("track-list/{i}/lang")).unwrap_or_default();
                    let title = m.get(&format!("track-list/{i}/title")).unwrap_or_default();
                    let name = [title, lang].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    let name = if name.is_empty() { format!("Track {id}") } else { format!("Track {id}: {name}") };
                    if ui.selectable_label(id == cur, name).clicked() {
                        m.set(prop, &id);
                    }
                }
                if !any {
                    ui.label(RichText::new("None in this file").color(MUTED));
                }
                if kind == "sub" {
                    ui.label(RichText::new("Tip: double-click a .srt file in the list to add it.").small().color(MUTED));
                    ui.horizontal(|ui| {
                        ui.label("Timing");
                        if ui.button(" − ").clicked() {
                            m.cmd(&["add", "sub-delay", "-0.1"]);
                        }
                        ui.label(format!("{:+.1} s", m.getf("sub-delay")));
                        if ui.button(" + ").clicked() {
                            m.cmd(&["add", "sub-delay", "0.1"]);
                        }
                    });
                }
            }

            section(ui, "Repeat");
            let lf = m.get("loop-file").unwrap_or_default();
            let lp = m.get("loop-playlist").unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                let (off, one, all) = (lf == "no" && lp == "no", lf != "no", lf == "no" && lp != "no");
                if ui.selectable_label(off, "Off").clicked() {
                    m.set("loop-file", "no");
                    m.set("loop-playlist", "no");
                }
                if ui.selectable_label(one, "This file").clicked() {
                    m.set("loop-file", "inf");
                }
                if ui.selectable_label(all, "Whole folder").clicked() {
                    m.set("loop-file", "no");
                    m.set("loop-playlist", "inf");
                }
            });
            let a = m.get("ab-loop-a").unwrap_or_default();
            let b = m.get("ab-loop-b").unwrap_or_default();
            let ab_label = match (a.as_str(), b.as_str()) {
                ("no", _) => "Repeat a part: set start (A)",
                (_, "no") => "Repeat a part: set end (B)",
                _ => "Stop repeating the part",
            };
            if ui.button(ab_label).clicked() {
                m.cmd(&["ab-loop"]);
            }

            section(ui, "Picture");
            if ui.button("📷  Take screenshot (saved to Desktop)").clicked() {
                m.cmd(&["screenshot"]);
            }

            section(ui, "Play from a link");
            ui.add(egui::TextEdit::singleline(url).id(egui::Id::new("url2")).hint_text("Paste a video link").desired_width(f32::INFINITY));
            go = ui.button("Play link").clicked();

            section(ui, "Keyboard shortcuts (same as YouTube)");
            egui::Grid::new("keys").num_columns(2).spacing(vec2(10.0, 3.0)).show(ui, |ui| {
                for (keys, what) in SHORTCUT_HELP {
                    ui.label(RichText::new(*keys).small().strong());
                    ui.label(RichText::new(*what).small().color(MUTED));
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
        });
        if go {
            self.open_url();
        }
    }

    fn placeholder(&mut self, ui: &mut egui::Ui, audio_title: Option<String>) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 120.0).max(10.0));
            if let Some(t) = audio_title {
                ui.label(RichText::new("🎵").size(72.0).color(AUDIO));
                ui.add_space(10.0);
                ui.label(RichText::new(t).size(20.0).strong());
                ui.label(RichText::new("Playing audio").color(MUTED));
                return;
            }
            ui.image((self.logo.id(), vec2(96.0, 96.0)));
            ui.add_space(14.0);
            ui.label(RichText::new("Pick something to play").size(22.0).strong());
            ui.label(RichText::new("Double-click a video, song or photo in the list on the left,\nor drag a file onto this window.").color(MUTED));
            ui.add_space(18.0);
            ui.label(RichText::new("Or paste a link").color(MUTED));
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 380.0).max(0.0) / 2.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.url).id(egui::Id::new("url1")).hint_text("https://…").desired_width(290.0).margin(vec2(10.0, 7.0)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.add(egui::Button::new("Play").fill(ACCENT).min_size(vec2(80.0, 32.0))).clicked() || enter {
                    self.open_url();
                }
            });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.mpv.as_ref().is_some_and(|m| !m.alive()) {
            self.mpv = None; // player quit (e.g. Q pressed on the video)
        }

        // Our window follows mpv's fullscreen state (button, F key, double-click, Esc all go through mpv).
        if let Some(m) = &self.mpv {
            let fs = m.get("fullscreen").as_deref() == Some("yes");
            if fs != self.fullscreen {
                self.fullscreen = fs;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fs));
                m.cmd(&["script-message", "osc-visibility", if fs { "auto" } else { "never" }, "no_osd"]);
            }
            if fs && ctx.input(|i| i.key_pressed(Key::Escape)) {
                m.set("fullscreen", "no");
            }
        }

        // Files dropped on the window play immediately.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if let Some(p) = dropped.first() {
            if p.is_dir() {
                self.cd(p.clone());
            } else if let Some(dir) = p.parent() {
                self.cd(dir.to_path_buf());
                if let Some(i) = self.entries.iter().position(|e| e.path == *p) {
                    self.sel = i;
                    self.open(i);
                }
            }
        }

        self.handle_keys(ctx);

        if !self.fullscreen {
            egui::SidePanel::left("browser")
                .resizable(true)
                .default_width(340.0)
                .width_range(260.0..=620.0)
                .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(12.0, 0.0)))
                .show(ctx, |ui| self.browser(ui));
            if self.mpv.is_some() {
                egui::TopBottomPanel::bottom("controls")
                    .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(14.0, 4.0)))
                    .show(ctx, |ui| self.controls(ui));
                if self.show_options {
                    egui::SidePanel::right("options")
                        .resizable(false)
                        .exact_width(270.0)
                        .frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(14.0, 0.0)))
                        .show(ctx, |ui| self.options(ui));
                }
            }
        }

        let ppp = ctx.pixels_per_point();
        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            let rect = ui.max_rect();
            let state = self.mpv.as_ref().map(|m| {
                let idle = m.get("idle-active").as_deref() == Some("yes");
                let has_video = m.get("current-tracks/video/id").is_some();
                (idle, has_video, m.get("media-title"))
            });
            let video_rect = (rect.width() >= 2.0 && rect.height() >= 2.0).then(|| {
                [(rect.min.x * ppp).round() as i32, (rect.min.y * ppp).round() as i32, (rect.width() * ppp).round() as i32, (rect.height() * ppp).round() as i32]
            });
            match state {
                Some((false, true, _)) => {
                    if let Some(h) = &mut self.host {
                        h.place(video_rect);
                    }
                }
                other => {
                    if let Some(h) = &mut self.host {
                        h.place(None);
                    }
                    let audio = match other {
                        Some((false, false, title)) => Some(title.unwrap_or_default()),
                        _ => None,
                    };
                    self.placeholder(ui, audio);
                }
            }
        });

        if self.mpv.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

fn main() -> eframe::Result {
    // Start in: folder given on the command line, else last folder, else Videos.
    let arg = std::env::args().nth(1).map(PathBuf::from);
    let start = arg
        .clone()
        .map(|p| if p.is_file() { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p })
        .or_else(|| state_file().and_then(|f| std::fs::read_to_string(f).ok()).map(PathBuf::from).filter(|p| p.is_dir()))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Videos")))
        .unwrap_or_else(|| PathBuf::from("C:\\"));

    let icon = egui::IconData { rgba: ICON.to_vec(), width: 64, height: 64 };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 720.0])
            .with_min_inner_size([760.0, 460.0])
            .with_title("RustyPlayer")
            .with_icon(Arc::new(icon))
            .with_drag_and_drop(true),
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(
        "RustyPlayer",
        opts,
        Box::new(move |cc| {
            let mut app = App::new(cc, start);
            // "Open with RustyPlayer" on a file plays it right away.
            if let Some(f) = arg.filter(|p| p.is_file()) {
                if let Some(i) = app.entries.iter().position(|e| e.path == f) {
                    app.sel = i;
                    app.open(i);
                }
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_dirs_first_and_classifies() {
        let d = std::env::temp_dir().join(format!("rustyplayer_test_{}", std::process::id()));
        std::fs::create_dir_all(d.join("zfolder")).unwrap();
        for f in ["b.MKV", "a.txt", "c.srt", "A.mp3"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let v = list_dir(&d).unwrap();
        let got: Vec<_> = v.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(got, [("zfolder", Kind::Dir), ("A.mp3", Kind::Audio), ("a.txt", Kind::Other), ("b.MKV", Kind::Video), ("c.srt", Kind::Sub)]);
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(fmt_time(3725.0), "1:02:05");
        assert_eq!(fmt_size(3 << 30), "3.0 GB");
        assert_eq!(fmt_size(1), "1 KB");
        assert_eq!(mpv_key(Key::K, false).as_deref(), Some("k"));
        assert_eq!(mpv_key(Key::N, true).as_deref(), Some("N"));
        assert_eq!(mpv_key(Key::Num7, false).as_deref(), Some("7"));
        assert_eq!(mpv_key(Key::Period, true).as_deref(), Some(">"));
        assert_eq!(mpv_key(Key::ArrowLeft, false).as_deref(), Some("LEFT"));
        assert_eq!(mpv_key(Key::F1, false), None);
    }
}
