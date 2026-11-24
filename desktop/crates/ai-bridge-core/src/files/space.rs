//! Free space on the disk that holds a path, as the operating system answers it for this user.

use std::path::Path;

/// The bytes this user may still write on the volume that holds `path`, a quota included, or `None`
/// when the system cannot say. `path` is a folder or file that exists.
#[cfg(windows)]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut available = 0u64;
    // SAFETY: `wide` is NUL-terminated and outlives the call; the two totals may be null.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

/// The bytes this user may still write on the volume that holds `path`, or `None` when the system
/// cannot say. `path` is a folder or file that exists.
#[cfg(unix)]
// The field types differ between platforms: `u32` blocks on macOS, `u64` on Linux.
#[allow(clippy::unnecessary_cast)]
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: all zeroes is a valid `statvfs`, which the call then fills.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is NUL-terminated and `stat` is a valid place to write.
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn free_space(_path: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_that_exists_has_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::free_space(dir.path()).is_some());
    }
}
