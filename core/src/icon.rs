//! The picture an app is shown with: its program's, its folder's, or one of the user's own.

use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf, Prefix};

use base64::Engine;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP,
    ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW};

/// A larger picture isn't an icon, and would slow the window down.
const LARGEST_PICTURE: u64 = 5_000_000;

/// Red, green, blue and transparency, top row first.
pub struct Icon {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// What programs built on these look like when their author didn't choose an icon: the average color of each part of a
/// 4 by 4 grid.
const STAND_INS: [&str; 2] = [
    // Node.js
    "0c16081d4c763ca644693ca60c120b1d407232ac74b65aff68a15cff396334ac32642dac67a855ff67a15bff315f2fac070f071d346030a6456a3ca60810081d",
    // Electron
    "0506071e22252caa23262daa0506071e22242caa4c5661ff505a65ff22242caa262931aa4f5964ff525d68ff23262eaa0506071e24272eaa24272eaa0506071e",
];

impl Icon {
    /// The largest icon in a program, a library or an .ico file. `index` counts from 0, or names a resource when
    /// negative.
    pub fn read(file: &Path, index: i32) -> Option<Self> {
        const SIZE: i32 = 256;
        let mut path = [0u16; 260];
        let wide: Vec<u16> = file.as_os_str().encode_wide().collect();
        path.get_mut(..wide.len()).filter(|_| wide.len() < 260)?.copy_from_slice(&wide);
        let mut icons = [HICON::default()];
        // SAFETY: the icon and everything made from it are released before returning.
        unsafe {
            let found = PrivateExtractIconsW(&path, index, SIZE, SIZE, Some(&mut icons), None, 0);
            if found == 0 || found == u32::MAX || icons[0].is_invalid() {
                return None;
            }
            let mut info = ICONINFO::default();
            let known = GetIconInfo(icons[0], &mut info);
            let icon = known.is_ok().then(|| read_pixels(info.hbmColor)).flatten();
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            let _ = DestroyIcon(icons[0]);
            icon
        }
    }

    /// The icon Explorer shows for a folder that has one of its own.
    pub fn of_folder(folder: &Path) -> Option<Self> {
        let (file, index) = named_in(&text(&fs::read(folder.join("desktop.ini")).ok()?))?;
        let file = folder.join(expand(&file));
        // Merely looking at a file on another computer tells that computer who's asking.
        let is_here = matches!(file.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)));
        if is_here { Self::read(&file, index) } else { None }
    }

    fn png(&self) -> Option<Vec<u8>> {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().ok()?.write_image_data(&self.pixels).ok()?;
        Some(file)
    }

    /// An address the window can show.
    pub fn address(&self) -> Option<String> {
        self.png().map(|file| address(&file))
    }

    /// Whether it's only there because the author chose none.
    pub fn is_stand_in(&self) -> bool {
        const CLOSE: u8 = 6;
        let own = self.fingerprint();
        STAND_INS.iter().any(|known| {
            let known = known.as_bytes().chunks(2).map(|pair| {
                let digits = std::str::from_utf8(pair).unwrap_or_default();
                u8::from_str_radix(digits, 16).unwrap_or_default()
            });
            own.iter().zip(known).all(|(own, known)| own.abs_diff(known) <= CLOSE)
        })
    }

    fn fingerprint(&self) -> [u8; 64] {
        let mut sums = [0u64; 64];
        let mut counts = [0u64; 16];
        for (place, pixel) in self.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (place as u32 % self.width, place as u32 / self.width);
            let cell = (y * 4 / self.height * 4 + x * 4 / self.width) as usize;
            let alpha = u64::from(pixel[3]);
            for color in 0..3 {
                sums[cell * 4 + color] += u64::from(pixel[color]) * alpha / 255;
            }
            sums[cell * 4 + 3] += alpha;
            counts[cell] += 1;
        }
        std::array::from_fn(|at| (sums[at] / counts[at / 4].max(1)) as u8)
    }
}

fn address(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

/// Reads one of the user's pictures, to keep as a PNG.
pub fn import(file: &Path) -> Result<Vec<u8>, String> {
    let unreadable = |_: io::Error| "This picture can't be opened.".to_owned();
    if file.metadata().map_err(unreadable)?.len() > LARGEST_PICTURE {
        return Err("This picture is too large. Choose one under 5 MB.".into());
    }
    if file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ico")) {
        return Icon::read(file, 0).and_then(|icon| icon.png()).ok_or("There is no icon in this file.".into());
    }
    let picture = fs::read(file).map_err(unreadable)?;
    let is_png = png::Decoder::new(io::Cursor::new(&picture)).read_info().is_ok();
    if is_png { Ok(picture) } else { Err("Only .ico and .png pictures can be used.".into()) }
}

pub fn kept_picture(file: &Path) -> Option<String> {
    fs::read(file).ok().map(|picture| address(&picture))
}

/// Windows writes it in UTF-16, and everything else in whatever it likes.
fn text(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(wide) => {
            let units: Vec<u16> = wide.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
            String::from_utf16_lossy(&units)
        }
        None => String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned(),
    }
}

/// The file and the icon's place in it that a desktop.ini names.
fn named_in(ini: &str) -> Option<(String, i32)> {
    let mut in_section = false;
    let (mut resource, mut file, mut index) = (None, None, 0);
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line.eq_ignore_ascii_case("[.ShellClassInfo]");
        } else if in_section && let Some((name, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            match name.trim().to_ascii_lowercase().as_str() {
                "iconresource" => {
                    let (path, place) = value.rsplit_once(',').unwrap_or((value, "0"));
                    resource = Some((path.trim().to_owned(), place.trim().parse().unwrap_or(0)));
                }
                "iconfile" => file = Some(value.to_owned()),
                "iconindex" => index = value.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    resource.or_else(|| file.map(|file| (file, index))).filter(|(file, _)| !file.is_empty())
}

/// `%SystemRoot%` and the like.
fn expand(path: &str) -> PathBuf {
    let mut parts = path.split('%');
    let mut whole = parts.next().unwrap_or_default().to_owned();
    while let Some(name) = parts.next() {
        match (std::env::var(name), parts.next()) {
            (Ok(value), Some(rest)) => whole.extend([value.as_str(), rest]),
            (_, rest) => whole.extend(["%", name, if rest.is_some() { "%" } else { "" }, rest.unwrap_or_default()]),
        }
    }
    PathBuf::from(whole)
}

/// # Safety
/// `bitmap` must be a bitmap that isn't selected into a device context.
unsafe fn read_pixels(bitmap: HBITMAP) -> Option<Icon> {
    // SAFETY: the pixel buffer has the size described by the header given with it.
    unsafe {
        let mut shape = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut shape).cast())) == 0 {
            return None;
        }
        let (width, height) = (shape.bmWidth, shape.bmHeight);
        if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
            return None;
        }
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None);
        let rows =
            GetDIBits(screen, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if rows != height {
            return None;
        }
        // Old icons have no transparency of their own, and would come out invisible.
        let opaque = pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0);
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            if opaque {
                pixel[3] = 255;
            }
        }
        Some(Icon { width: width as u32, height: height as u32, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(color: [u8; 4]) -> Icon {
        Icon { width: 32, height: 32, pixels: color.repeat(32 * 32) }
    }

    /// An .ico file holding one PNG.
    fn ico(icon: &Icon) -> Vec<u8> {
        let png = icon.png().unwrap();
        let mut file = vec![0, 0, 1, 0, 1, 0, icon.width as u8, icon.height as u8, 0, 0, 1, 0, 32, 0];
        file.extend((png.len() as u32).to_le_bytes());
        file.extend(22u32.to_le_bytes());
        file.extend(png);
        file
    }

    #[test]
    fn finds_the_folders_own_icon() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("own icon.ico"), ico(&plain([200, 10, 10, 255]))).unwrap();
        let red = |ini: &[u8]| {
            fs::write(folder.path().join("desktop.ini"), ini).unwrap();
            // Enlarging it changes the color a little.
            Icon::of_folder(folder.path())
                .map(|icon| icon.fingerprint())
                .is_some_and(|own| own[0] > 190 && own[1] < 20 && own[3] > 250)
        };
        let ini = "[ViewState]\r\nMode=\r\n[.ShellClassInfo]\r\nIconResource=own icon.ico,0\r\n";
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain(ini.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert!(red(ini.as_bytes()));
        assert!(red(&wide));
        assert!(red(b"[.shellclassinfo]\niconfile=own icon.ico\niconindex=0"));
        assert!(!red(b"[Other]\nIconResource=own icon.ico,0"));
        assert!(!red(b"[.ShellClassInfo]\nIconResource=gone.ico,0"));
        for elsewhere in [r"\\server\share\a.ico", r"\\?\UNC\server\share\a.ico", "//server/share/a.ico"] {
            assert!(!red(format!("[.ShellClassInfo]\nIconResource={elsewhere},0").as_bytes()));
        }
    }

    #[test]
    fn fills_in_windows_folders() {
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand(r"%SystemRoot%\a.dll"), PathBuf::from(format!(r"{root}\a.dll")));
        assert_eq!(expand(r"100% %nothing here%\a"), PathBuf::from(r"100% %nothing here%\a"));
    }

    #[test]
    fn knows_icons_nobody_chose() {
        let known: Vec<u8> =
            (0..128).step_by(2).map(|at| u8::from_str_radix(&STAND_INS[0][at..at + 2], 16).unwrap()).collect();
        let mut icon = plain([0; 4]);
        for (place, pixel) in icon.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let cell = (place / 32 / 8 * 4 + place % 32 / 8) * 4;
            let alpha = u32::from(known[cell + 3]);
            *pixel = std::array::from_fn(|at| {
                if at == 3 { alpha as u8 } else { (u32::from(known[cell + at]) * 255 / alpha).min(255) as u8 }
            });
        }
        assert!(icon.is_stand_in());
        assert!(!plain([200, 10, 10, 255]).is_stand_in() && !plain([0; 4]).is_stand_in());
    }

    #[test]
    fn takes_only_pictures() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            fs::write(folder.path().join(name), bytes).unwrap();
            import(&folder.path().join(name))
        };
        let icon = plain([1, 2, 3, 255]);
        let png = icon.png().unwrap();
        assert_eq!(file("a.PNG", &png), Ok(png.clone()));
        assert!(png::Decoder::new(io::Cursor::new(file("a.ico", &ico(&icon)).unwrap())).read_info().is_ok());
        assert!(file("b.png", b"<svg/>").is_err() && file("b.ico", b"nothing").is_err());
        assert!(file("c.png", &vec![0; LARGEST_PICTURE as usize + 1]).unwrap_err().contains("too large"));
    }
}
