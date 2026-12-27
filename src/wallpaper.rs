//! Поиск и разбор обоев рабочего стола.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::Result;

use crate::color::{self, Seed};

pub type Stamp = (PathBuf, Option<SystemTime>);

#[cfg(windows)]
pub fn locate() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            data: *mut core::ffi::c_void,
            flags: u32,
        ) -> i32;
    }
    const SPI_GETDESKWALLPAPER: u32 = 0x0073;

    let mut buf = [0u16; 1024];
    // SAFETY: буфер живёт весь вызов, его длина передана вторым аргументом.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            buf.as_mut_ptr().cast(),
            0,
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    // Пустой путь означает однотонный фон.
    if ok != 0 && len == 0 {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&buf[..len]));
    if ok != 0 && path.is_file() {
        return Some(path);
    }
    let cached = PathBuf::from(std::env::var_os("APPDATA")?)
        .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    cached.is_file().then_some(cached)
}

#[cfg(not(windows))]
pub fn locate() -> Option<PathBuf> {
    None
}

pub fn stamp(path: PathBuf) -> Stamp {
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    (path, modified)
}

pub fn load(path: &Path) -> Result<Seed> {
    let image = image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?
        .thumbnail(96, 96)
        .to_rgb8();
    Ok(color::seed(image.pixels().map(|p| p.0)))
}
