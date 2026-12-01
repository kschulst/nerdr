use ghostty_sys::*;
use std::ffi::c_void;

pub(super) unsafe fn terminal_get<T: Default>(
    term: GhosttyTerminal,
    data: GhosttyTerminalData,
) -> Option<T> {
    let mut out = T::default();
    let r = ghostty_terminal_get(term, data, &mut out as *mut T as *mut c_void);
    (r == GHOSTTY_SUCCESS).then_some(out)
}

pub(super) unsafe fn mode(term: GhosttyTerminal, mode: GhosttyMode) -> bool {
    let mut config = GhosttyTerminalModeConfig { mode, value: false };
    let r = ghostty_terminal_get(
        term,
        GHOSTTY_TERMINAL_DATA_MODE,
        &mut config as *mut _ as *mut c_void,
    );
    r == GHOSTTY_SUCCESS && config.value
}

/// Libghostty writes into a caller buffer and reports the size it needed when the buffer is
/// too small, so one retry always fits.
pub(super) fn encode_with(
    mut call: impl FnMut(*mut u8, usize, &mut usize) -> GhosttyResult,
) -> Result<Vec<u8>, GhosttyResult> {
    let mut buf = vec![0u8; 128];
    let mut written = 0usize;
    let mut r = call(buf.as_mut_ptr(), buf.len(), &mut written);
    if r == GHOSTTY_OUT_OF_SPACE {
        buf = vec![0u8; written];
        r = call(buf.as_mut_ptr(), buf.len(), &mut written);
    }
    if r != GHOSTTY_SUCCESS {
        return Err(r);
    }
    buf.truncate(written);
    Ok(buf)
}
