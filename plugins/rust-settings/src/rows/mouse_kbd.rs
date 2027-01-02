//! Mouse & keyboard live parameters on the System page (SysOpt 0–4):
//! pointer speed, primary button, pointer precision, keyboard repeat
//! delay and rate. Each write goes to the registry and live through
//! SPI, reads both back, and on any refusal rolls the registry AND
//! the live parameter back to what they were (system_opts::with_rollback).

use super::*;
use super::system_opts::{KBD, MOUSE, num, spi, spi_get, with_rollback};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_SWAPBUTTON, SPI_GETKEYBOARDDELAY, SPI_GETKEYBOARDSPEED, SPI_GETMOUSE,
    SPI_GETMOUSESPEED, SPI_SETKEYBOARDDELAY, SPI_SETKEYBOARDSPEED, SPI_SETMOUSE,
    SPI_SETMOUSEBUTTONSWAP, SPI_SETMOUSESPEED, SystemParametersInfoW,
};

pub(crate) fn swap_on() -> Option<bool> { Some(num(MOUSE, "SwapMouseButtons", 0, 0, 1) == 1) }
/// The live swap state (SM_SWAPBUTTON), not the registry copy.
fn swap_live() -> Option<bool> { Some(unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0) }
/// The live mouse thresholds + acceleration (SPI_GETMOUSE).
fn mouse_live() -> Option<[i32; 3]> {
    let mut q = [0i32; 3];
    (unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, q.as_mut_ptr() as _, 0) } != 0).then_some(q)
}
pub(crate) fn precision_on() -> Option<bool> { Some(num(MOUSE, "MouseSpeed", 1, 0, 1) == 1) }
pub(crate) fn mouse_text() -> String { num(MOUSE, "MouseSensitivity", 10, 1, 20).to_string() }
pub(crate) fn delay_text() -> String { num(KBD, "KeyboardDelay", 1, 0, 3).to_string() }
pub(crate) fn rate_text() -> String { num(KBD, "KeyboardSpeed", 31, 0, 31).to_string() }

/// Picker entry `i` of SysOpt 0/3/4, already range-checked by the caller.
pub(crate) fn apply_picker(id: u8, i: usize) -> Result<(), bool> {
    match id {
        0 => {
            let old = unsafe { spi_get(SPI_GETMOUSESPEED) };
            with_rollback(&[(MOUSE, "MouseSensitivity", i as u32 + 1)],
                || unsafe { spi(SPI_SETMOUSESPEED, 0, (i + 1) as *mut _) && spi_get(SPI_GETMOUSESPEED) == Some(i as u32 + 1) },
                || old.is_some_and(|v| unsafe { spi(SPI_SETMOUSESPEED, 0, v as usize as *mut _) && spi_get(SPI_GETMOUSESPEED) == Some(v) }))
        }
        3 => {
            let old = unsafe { spi_get(SPI_GETKEYBOARDDELAY) };
            with_rollback(&[(KBD, "KeyboardDelay", i as u32)],
                || unsafe { spi(SPI_SETKEYBOARDDELAY, i as u32, null_mut()) && spi_get(SPI_GETKEYBOARDDELAY) == Some(i as u32) },
                || old.is_some_and(|v| unsafe { spi(SPI_SETKEYBOARDDELAY, v, null_mut()) && spi_get(SPI_GETKEYBOARDDELAY) == Some(v) }))
        }
        _ => {
            let old = unsafe { spi_get(SPI_GETKEYBOARDSPEED) };
            with_rollback(&[(KBD, "KeyboardSpeed", i as u32)],
                || unsafe { spi(SPI_SETKEYBOARDSPEED, i as u32, null_mut()) && spi_get(SPI_GETKEYBOARDSPEED) == Some(i as u32) },
                || old.is_some_and(|v| unsafe { spi(SPI_SETKEYBOARDSPEED, v, null_mut()) && spi_get(SPI_GETKEYBOARDSPEED) == Some(v) }))
        }
    }
}

/// Switch SysOpt 1 (primary button) or 2 (pointer precision), flipped.
pub(crate) fn toggle_switch(id: u8) -> Result<(), bool> {
    if id == 1 {
        let on = num(MOUSE, "SwapMouseButtons", 0, 0, 1) == 0;
        with_rollback(&[(MOUSE, "SwapMouseButtons", u32::from(on))],
            || (unsafe { spi(SPI_SETMOUSEBUTTONSWAP, u32::from(on), null_mut()) }) && swap_live() == Some(on),
            || (unsafe { spi(SPI_SETMOUSEBUTTONSWAP, u32::from(!on), null_mut()) }) && swap_live() == Some(!on))
    } else {
        let on = num(MOUSE, "MouseSpeed", 1, 0, 1) == 0;
        let (t1, t2) = if on { (6, 10) } else { (0, 0) };
        let old_live = mouse_live();
        with_rollback(
            &[(MOUSE, "MouseSpeed", u32::from(on)), (MOUSE, "MouseThreshold1", t1 as u32), (MOUSE, "MouseThreshold2", t2 as u32)],
            || {
                let mut p = [t1, t2, i32::from(on)];
                (unsafe { spi(SPI_SETMOUSE, 0, p.as_mut_ptr() as _) }) && mouse_live() == Some(p)
            },
            || old_live.is_some_and(|mut p| (unsafe { spi(SPI_SETMOUSE, 0, p.as_mut_ptr() as _) }) && mouse_live() == Some(p)),
        )
    }
}
