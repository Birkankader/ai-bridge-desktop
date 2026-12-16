//! Whether this session's screen is locked (Win+L, the lock after the computer went unused, a lock
//! that a policy starts). The office reads it to show that the user is away; computer use reads it to
//! refuse at once what needs the screen (the mouse, the keyboard, a capture of the display) and to
//! point at the tools that still work behind the lock screen.

/// True while this session's screen is locked, as Terminal Services tells it. False when it is not,
/// when Windows will not say, and on every other system.
pub fn locked() -> bool {
    imp::locked()
}

#[cfg(windows)]
mod imp {
    pub(super) fn locked() -> bool {
        use windows_sys::Win32::System::RemoteDesktop::{
            WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfoEx, WTSINFOEXW,
            WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
        };
        let mut buffer: *mut u16 = std::ptr::null_mut();
        let mut bytes = 0u32;
        // SAFETY: the out pointers are valid; the buffer the call allocates is freed below.
        let ok = unsafe {
            WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut buffer,
                &mut bytes,
            )
        };
        if ok == 0 || buffer.is_null() {
            return false;
        }
        let size = usize::try_from(bytes).unwrap_or(0);
        let locked = if size >= std::mem::size_of::<WTSINFOEXW>() {
            // SAFETY: the call wrote a WTSINFOEXW of at least its size at `buffer`; level 1 is the
            // one variant of its union.
            let info = unsafe { std::ptr::read_unaligned(buffer.cast::<WTSINFOEXW>()) };
            info.Level == 1
                && unsafe { info.Data.WTSInfoExLevel1.SessionFlags }
                    == i32::try_from(WTS_SESSIONSTATE_LOCK).unwrap_or(0)
        } else {
            false
        };
        // SAFETY: `buffer` came from WTSQuerySessionInformationW.
        unsafe { WTSFreeMemory(buffer.cast()) };
        locked
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn locked() -> bool {
        false
    }
}
