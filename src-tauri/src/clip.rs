//! The system clipboard: listening for copies, reading and writing the formats ClipboardJunkie keeps,
//! and pasting into the window that was in front before the chooser opened.
//! Windows uses the Win32 clipboard and Ctrl+V; macOS uses NSPasteboard and Cmd+V.

/// What one copy held, in the formats ClipboardJunkie keeps.
#[derive(Default, Clone)]
pub struct ClipData {
    pub text: Option<String>,
    /// "HTML Format" as Windows stores it (UTF-8 with a small header), or plain HTML on macOS
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
    pub files: Option<Vec<String>>,
}

impl ClipData {
    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(|t| t.is_empty())
            && self.png.is_none()
            && self.files.is_none()
    }
    pub fn size(&self) -> usize {
        self.text.as_ref().map_or(0, |t| t.len())
            + self.html.as_ref().map_or(0, |h| h.len())
            + self.rtf.as_ref().map_or(0, |h| h.len())
            + self.png.as_ref().map_or(0, |p| p.len())
    }
}

/// The links in an "HTML Format" copy as (text, url), in page order, each url once.
/// Relative links are made whole from the copy's SourceURL; links that go nowhere (#top, javascript:) are left out.
pub fn links(html: &[u8]) -> Vec<(String, String)> {
    let s = String::from_utf8_lossy(html);
    let lower = s.to_ascii_lowercase(); // same byte offsets as `s`
    let origin = source_origin(&s);
    let mut out: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while let Some(p) = lower[i..].find("<a") {
        let after = i + p + 2;
        if !lower[after..].starts_with(|c: char| c.is_ascii_whitespace()) {
            i = after;
            continue;
        }
        let Some(gt) = lower[after..].find('>') else {
            break;
        };
        let tag_end = after + gt;
        let close = lower[tag_end..]
            .find("</a")
            .map_or(s.len(), |c| tag_end + c);
        i = close;
        let Some(href) = attr(&s[after..tag_end], "href").map(|h| decode(&h)) else {
            continue;
        };
        let url = if href.starts_with("http://")
            || href.starts_with("https://")
            || href.starts_with("mailto:")
        {
            href
        } else if href.starts_with("//") {
            format!("https:{href}")
        } else if let (true, Some(o)) = (href.starts_with('/'), &origin) {
            format!("{o}{href}")
        } else {
            continue;
        };
        let text = decode(&strip_tags(&s[tag_end + 1..close]))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        match out.iter_mut().find(|(_, u)| *u == url) {
            Some(seen) if seen.0.is_empty() => seen.0 = text,
            Some(_) => {}
            None => out.push((text, url)),
        }
    }
    out
}

/// "https://site" from the SourceURL line of the HTML Format header.
fn source_origin(s: &str) -> Option<String> {
    let line = s
        .lines()
        .take(12)
        .find_map(|l| l.strip_prefix("SourceURL:"))?
        .trim();
    let rest = line.split_once("://")?;
    Some(format!("{}://{}", rest.0, rest.1.split('/').next()?))
}

/// The value of attribute `name` in the inside of a tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find(name) {
        let at = from + p;
        from = at + name.len();
        if at > 0 && !lower.as_bytes()[at - 1].is_ascii_whitespace() {
            continue; // data-href and the like
        }
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        return Some(match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or("").to_string(),
            _ => rest
                .split(|c: char| c.is_ascii_whitespace() || c == '>')
                .next()
                .unwrap_or("")
                .to_string(),
        });
    }
    None
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn decode(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

/// One copy as the listener saw it.
pub struct Captured {
    pub data: ClipData,
    /// a password manager (or another app) asked clipboard tools not to record this copy
    pub marked_private: bool,
    /// the program that made the copy: its exe file name on Windows, its executable name on macOS
    pub source: Option<String>,
    pub seq: u32,
}

/// Turns a Windows DIB (CF_DIB: a bitmap without its file header) into PNG bytes.
#[cfg_attr(not(windows), allow(dead_code))] // the Windows bitmap format; the tests run everywhere
pub fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(dib[o..o + 4].try_into().unwrap());
    let header = u32_at(0) as usize;
    let bits = u16::from_le_bytes(dib[14..16].try_into().unwrap()) as u32;
    let compression = u32_at(16);
    let used = u32_at(32);
    let colors = if used > 0 {
        used
    } else if bits <= 8 {
        1 << bits
    } else {
        0
    };
    let masks = if compression == 3 && header == 40 {
        12
    } else {
        0
    };
    let offset = 14 + header + masks + colors as usize * 4;
    let mut bmp = Vec::with_capacity(dib.len() + 14);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((dib.len() + 14) as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&(offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).ok()?;
    // 32 bit clipboard bitmaps usually leave alpha at zero, which would make the picture invisible
    let img = if bits == 32 && img.to_rgba8().pixels().all(|p| p.0[3] == 0) {
        image::DynamicImage::ImageRgb8(img.to_rgb8())
    } else {
        img
    };
    encode_png(&img)
}

pub fn encode_png(img: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// PNG bytes back to a 24 bit DIB for apps that only understand CF_DIB.
#[cfg_attr(not(windows), allow(dead_code))] // the Windows bitmap format; the tests run everywhere
pub fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(png).ok()?;
    let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
    let mut out = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut out, image::ImageFormat::Bmp).ok()?;
    let bmp = out.into_inner();
    (bmp.len() > 14).then(|| bmp[14..].to_vec())
}

/// A small PNG preview, at most `max` pixels on its longest side.
pub fn thumbnail(png: &[u8], max: u32) -> Option<Vec<u8>> {
    let img = image::load_from_memory(png).ok()?;
    encode_png(&img.thumbnail(max, max))
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        ffi::c_void,
        ptr::null_mut,
        sync::{OnceLock, mpsc},
        thread,
        time::Duration,
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            DataExchange::*,
            LibraryLoader::GetModuleHandleW,
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{Input::KeyboardAndMouse::*, Shell::DragQueryFileW, WindowsAndMessaging::*},
    };

    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn format(name: &str) -> u32 {
        let w = wide(name);
        unsafe { RegisterClipboardFormatW(w.as_ptr()) }
    }

    pub fn sequence() -> u32 {
        unsafe { GetClipboardSequenceNumber() }
    }

    /// Holds the clipboard open; closes it when dropped. Other apps hold it briefly too, so retry for a moment.
    struct Open;
    impl Open {
        fn new() -> Option<Open> {
            for _ in 0..25 {
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Some(Open);
                }
                thread::sleep(Duration::from_millis(20));
            }
            None
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }

    fn has(fmt: u32) -> bool {
        fmt != 0 && unsafe { IsClipboardFormatAvailable(fmt) } != 0
    }

    fn bytes(fmt: u32) -> Option<Vec<u8>> {
        if !has(fmt) {
            return None;
        }
        unsafe {
            let h = GetClipboardData(fmt);
            if h.is_null() {
                return None;
            }
            let size = GlobalSize(h);
            let p = GlobalLock(h) as *const u8;
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p, size).to_vec();
            GlobalUnlock(h);
            Some(v)
        }
    }

    fn text() -> Option<String> {
        let b = bytes(CF_UNICODETEXT)?;
        let w: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        Some(String::from_utf16_lossy(&w))
    }

    fn files() -> Option<Vec<String>> {
        if !has(CF_HDROP) {
            return None;
        }
        unsafe {
            let h = GetClipboardData(CF_HDROP);
            if h.is_null() {
                return None;
            }
            let n = DragQueryFileW(h, u32::MAX, null_mut(), 0);
            let mut out = Vec::new();
            for i in 0..n {
                let len = DragQueryFileW(h, i, null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            (!out.is_empty()).then_some(out)
        }
    }

    /// Formats password managers and other apps set to say "do not record this copy".
    fn marked_private() -> bool {
        if has(format("ExcludeClipboardContentFromMonitorProcessing"))
            || has(format("Clipboard Viewer Ignore"))
        {
            return true;
        }
        // these two hold a DWORD: zero means "keep it out of history / the cloud"
        ["CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"]
            .iter()
            .any(|f| {
                bytes(format(f)).is_some_and(|b| {
                    b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0
                })
            })
    }

    fn exe_of_window(hwnd: HWND) -> Option<String> {
        if hwnd.is_null() {
            return None;
        }
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            path.rsplit('\\').next().map(|s| s.to_string())
        }
    }

    /// Reads what is on the clipboard now.
    pub fn read() -> Option<Captured> {
        let seq = sequence();
        let owner = unsafe { GetClipboardOwner() };
        let source =
            exe_of_window(owner).or_else(|| exe_of_window(unsafe { GetForegroundWindow() }));
        // Copy the raw bytes and close the clipboard straight away: the app that copied may
        // still want it, so converting a DIB to PNG waits until after.
        let (png, dib, mut data, marked_private) = {
            let _open = Open::new()?;
            let png = bytes(format("PNG")).filter(|b| b.starts_with(b"\x89PNG"));
            let dib = if png.is_none() { bytes(CF_DIB) } else { None };
            let data = ClipData {
                text: text(),
                html: bytes(format("HTML Format")),
                rtf: bytes(format("Rich Text Format")),
                png: None,
                files: files(),
            };
            (png, dib, data, marked_private())
        };
        data.png = png.or_else(|| dib.and_then(|d| dib_to_png(&d)));
        Some(Captured {
            data,
            marked_private,
            source,
            seq,
        })
    }

    fn put(fmt: u32, data: &[u8]) {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1));
            if h.is_null() {
                return;
            }
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            GlobalUnlock(h);
            SetClipboardData(fmt, h);
        }
    }

    fn utf16z(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|c| c.to_le_bytes())
            .collect()
    }

    /// Puts an item on the clipboard. `plain` writes only its text. Returns the clipboard's new sequence number,
    /// so the listener can tell this write from a real copy.
    pub fn write(data: &ClipData, plain: bool) -> Option<u32> {
        let _open = Open::new()?;
        unsafe { EmptyClipboard() };
        if let Some(t) = &data.text {
            put(CF_UNICODETEXT, &utf16z(t));
        }
        if !plain {
            if let Some(h) = &data.html {
                put(format("HTML Format"), h);
            }
            if let Some(r) = &data.rtf {
                put(format("Rich Text Format"), r);
            }
            if let Some(p) = &data.png {
                put(format("PNG"), p);
                if let Some(dib) = png_to_dib(p) {
                    put(CF_DIB, &dib);
                }
            }
            if let Some(files) = &data.files {
                // DROPFILES header (20 bytes), then the paths as UTF-16, each ending in a zero, plus a final zero
                let mut v = Vec::new();
                v.extend_from_slice(&20u32.to_le_bytes());
                v.extend_from_slice(&[0u8; 12]);
                v.extend_from_slice(&1u32.to_le_bytes());
                for f in files {
                    v.extend(utf16z(f));
                }
                v.extend_from_slice(&[0, 0]);
                put(CF_HDROP, &v);
            }
        } else if data.text.is_none() {
            if let Some(files) = &data.files {
                put(CF_UNICODETEXT, &utf16z(&files.join("\r\n")));
            }
        }
        drop(_open);
        Some(sequence())
    }

    /// Empties the clipboard if it still holds the copy with this sequence number.
    pub fn clear_if(seq: u32) {
        if sequence() == seq {
            if let Some(_o) = Open::new() {
                unsafe { EmptyClipboard() };
            }
        }
    }

    pub fn foreground() -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    /// Brings back the window that was in front and presses Ctrl+V in it.
    pub fn paste_into(hwnd: isize) {
        unsafe {
            if hwnd != 0 {
                SetForegroundWindow(hwnd as HWND);
            }
            thread::sleep(Duration::from_millis(80));
            // let go of anything still held from the chooser's shortcut first
            let held = [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .into_iter()
                .filter(|&k| GetAsyncKeyState(k as i32) < 0)
                .map(|k| key(k, true));
            let mut inputs: Vec<INPUT> = held.collect();
            inputs.extend([
                key(VK_CONTROL, false),
                key(0x56, false),
                key(0x56, true),
                key(VK_CONTROL, true),
            ]);
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            );
        }
    }

    static COPIED: OnceLock<mpsc::Sender<()>> = OnceLock::new();

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg == WM_CLIPBOARDUPDATE {
            if let Some(tx) = COPIED.get() {
                let _ = tx.send(());
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }

    /// How long the clipboard must stay unchanged before it is read. Some apps (Explorer's
    /// address bar, Office) set a copy in several steps, opening the clipboard each time; reading
    /// in between holds it open and makes their next step, and so the copy, fail.
    const SETTLE: Duration = Duration::from_millis(150);

    /// Calls `on_copy` on a thread of its own every time anything is copied, until the app quits.
    pub fn listen(on_copy: impl Fn() + Send + Sync + 'static) {
        let (tx, rx) = mpsc::channel::<()>();
        let _ = COPIED.set(tx);
        thread::spawn(move || {
            while rx.recv().is_ok() {
                // wait until no further change arrives for SETTLE, then read once
                while rx.recv_timeout(SETTLE).is_ok() {}
                on_copy();
            }
        });
        thread::spawn(|| unsafe {
            let class = wide("ClipboardJunkieListener");
            let instance = GetModuleHandleW(null_mut());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                instance,
                std::ptr::null::<c_void>(),
            );
            if hwnd.is_null() {
                return;
            }
            AddClipboardFormatListener(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }
}

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_app_kit::{
        NSApplicationActivationOptions, NSPasteboard, NSPasteboardType, NSPasteboardTypeFileURL,
        NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeRTF, NSPasteboardTypeString,
        NSPasteboardTypeTIFF, NSPasteboardWriting, NSRunningApplication, NSWorkspace,
    };
    use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
    use objc2_foundation::{NSArray, NSData, NSString, NSURL};
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::Duration,
    };

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    fn board() -> Retained<NSPasteboard> {
        NSPasteboard::generalPasteboard()
    }

    pub fn sequence() -> u32 {
        board().changeCount() as u32
    }

    fn data(pb: &NSPasteboard, t: &NSPasteboardType) -> Option<Vec<u8>> {
        pb.dataForType(t)
            .map(|d| d.to_vec())
            .filter(|d| !d.is_empty())
    }

    fn files(pb: &NSPasteboard) -> Option<Vec<String>> {
        let items = pb.pasteboardItems()?;
        let out: Vec<String> = items
            .iter()
            .filter_map(|item| item.stringForType(unsafe { NSPasteboardTypeFileURL }))
            .filter_map(|u| NSURL::URLWithString(&u)?.path())
            .map(|p| p.to_string())
            .collect();
        (!out.is_empty()).then_some(out)
    }

    /// The nspasteboard.org markers password managers (1Password, KeePassXC, Bitwarden) set to say
    /// "do not record this copy", plus the ones for copies an app makes on its own.
    fn marked_private(pb: &NSPasteboard) -> bool {
        const PRIVATE: [&str; 3] = [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
            "org.nspasteboard.AutoGeneratedType",
        ];
        pb.types().is_some_and(|types| {
            types
                .iter()
                .any(|t| PRIVATE.contains(&t.to_string().as_str()))
        })
    }

    /// The app in front, which on macOS is nearly always the one that copied.
    fn front_app() -> Option<String> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        app.executableURL()
            .and_then(|u| u.lastPathComponent())
            .or_else(|| app.localizedName())
            .map(|n| n.to_string())
    }

    pub fn read() -> Option<Captured> {
        let pb = board();
        let seq = pb.changeCount() as u32;
        let png = data(&pb, unsafe { NSPasteboardTypePNG })
            .filter(|b| b.starts_with(b"\x89PNG"))
            .or_else(|| {
                let tiff = data(&pb, unsafe { NSPasteboardTypeTIFF })?;
                let img =
                    image::load_from_memory_with_format(&tiff, image::ImageFormat::Tiff).ok()?;
                encode_png(&img)
            });
        let data = ClipData {
            text: pb
                .stringForType(unsafe { NSPasteboardTypeString })
                .map(|s| s.to_string()),
            html: data(&pb, unsafe { NSPasteboardTypeHTML }),
            rtf: data(&pb, unsafe { NSPasteboardTypeRTF }),
            png,
            files: files(&pb),
        };
        Some(Captured {
            marked_private: marked_private(&pb),
            source: front_app(),
            data,
            seq,
        })
    }

    pub fn write(data: &ClipData, plain: bool) -> Option<u32> {
        let pb = board();
        pb.clearContents();
        if !plain {
            if let Some(files) = &data.files {
                // one pasteboard item per file, as Finder does
                let urls: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = files
                    .iter()
                    .map(|f| {
                        ProtocolObject::from_retained(NSURL::fileURLWithPath(&NSString::from_str(
                            f,
                        )))
                    })
                    .collect();
                pb.writeObjects(&NSArray::from_retained_slice(&urls));
            }
        }
        let text = match (&data.text, &data.files) {
            (Some(t), _) => Some(t.clone()),
            (None, Some(f)) if plain => Some(f.join("\n")),
            _ => None,
        };
        if let Some(t) = text {
            pb.setString_forType(&NSString::from_str(&t), unsafe { NSPasteboardTypeString });
        }
        if !plain {
            let put = |b: &Option<Vec<u8>>, t: &NSPasteboardType| {
                if let Some(b) = b {
                    pb.setData_forType(Some(&NSData::with_bytes(b)), t);
                }
            };
            put(&data.html, unsafe { NSPasteboardTypeHTML });
            put(&data.rtf, unsafe { NSPasteboardTypeRTF });
            put(&data.png, unsafe { NSPasteboardTypePNG });
        }
        Some(pb.changeCount() as u32)
    }

    pub fn clear_if(seq: u32) {
        let pb = board();
        if pb.changeCount() as u32 == seq {
            pb.clearContents();
        }
    }

    /// The process id of the app in front.
    pub fn foreground() -> isize {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map_or(0, |a| a.processIdentifier() as isize)
    }

    /// macOS only lets an app press keys for another once it is allowed under
    /// Privacy & Security > Accessibility. Until then, open that page once per run.
    fn may_press_keys() -> bool {
        static ASKED: AtomicBool = AtomicBool::new(false);
        if unsafe { AXIsProcessTrusted() } {
            return true;
        }
        if !ASKED.swap(true, Ordering::SeqCst) {
            let _ = std::process::Command::new("open")
                .arg(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                )
                .spawn();
        }
        false
    }

    /// Brings back the app that was in front and presses Cmd+V in it.
    pub fn paste_into(pid: isize) {
        if !may_press_keys() {
            return;
        }
        if pid != 0 {
            if let Some(app) =
                NSRunningApplication::runningApplicationWithProcessIdentifier(pid as _)
            {
                #[allow(deprecated)] // still the way to take focus back from a menu bar app
                app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            }
        }
        thread::sleep(Duration::from_millis(120));
        const KEY_V: u16 = 9; // kVK_ANSI_V
        for down in [true, false] {
            let ev = CGEvent::new_keyboard_event(None, KEY_V, down);
            // setting the flags outright also drops anything still held from the chooser's shortcut
            CGEvent::set_flags(ev.as_deref(), CGEventFlags::MaskCommand);
            CGEvent::post(CGEventTapLocation::HIDEventTap, ev.as_deref());
        }
    }

    /// macOS has no copy notification, so watch the pasteboard's change count, as every clipboard tool there does.
    pub fn listen(on_copy: impl Fn() + Send + Sync + 'static) {
        thread::spawn(move || {
            let mut last = sequence();
            loop {
                thread::sleep(Duration::from_millis(250));
                let now = sequence();
                if now != last {
                    last = now;
                    on_copy();
                }
            }
        });
    }
}

/// Builds on other systems for `cargo check` in the cloud; the app itself runs on Windows and macOS.
#[cfg(not(any(windows, target_os = "macos")))]
mod stub {
    use super::*;
    pub fn sequence() -> u32 {
        0
    }
    pub fn read() -> Option<Captured> {
        None
    }
    pub fn write(_: &ClipData, _: bool) -> Option<u32> {
        None
    }
    pub fn clear_if(_: u32) {}
    pub fn foreground() -> isize {
        0
    }
    pub fn paste_into(_: isize) {}
    pub fn listen(_: impl Fn() + Send + Sync + 'static) {}
}
#[cfg(not(any(windows, target_os = "macos")))]
pub use stub::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_from_html_format() {
        let html = "Version:0.9\r\nSourceURL:https://example.com/app/lessons/x\r\n<html><body><!--StartFragment--><ul>\
            <li><a class=\"card\" href=\"https://bandcamp.com\"><img src=\"b.png\"></a> <a href=\"https://bandcamp.com\">Band&amp;camp</a></li>\
            <li><a data-href=\"nope\" href='/shop?a=1&amp;b=2'>Our <b>shop</b></a></li>\
            <li><a href=\"#top\">Top</a> <a href=\"javascript:void(0)\">Menu</a> <abbr>x</abbr></li>\
            </ul><!--EndFragment--></body></html>";
        assert_eq!(
            links(html.as_bytes()),
            vec![
                ("Band&camp".to_string(), "https://bandcamp.com".to_string()),
                (
                    "Our shop".to_string(),
                    "https://example.com/shop?a=1&b=2".to_string()
                )
            ]
        );
        assert!(links(b"<p>no links here</p>").is_empty());
    }

    #[test]
    fn png_dib_round_trip() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(5, 3, |x, y| {
            image::Rgb([x as u8 * 40, y as u8 * 80, 7])
        }));
        let png = encode_png(&img).unwrap();
        let dib = png_to_dib(&png).unwrap();
        let back = image::load_from_memory(&dib_to_png(&dib).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(back.dimensions(), (5, 3));
        assert_eq!(back.get_pixel(4, 2).0, [160, 160, 7]);
    }
}
