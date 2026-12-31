//! CPU affinity: exact masks, per-core toggling, and the persistent-rule
//! form (rule bits mapped onto the system mask).
use super::process::{SetProcessAffinityMask64, image_name, with_proc};
use winapi::um::{
    winbase::GetProcessAffinityMask,
    winnt::{HANDLE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION},
};

/// Rule bits onto a system mask: bit i of `bits` selects the i-th set bit of
/// `system`. u64::MAX therefore means every CPU the system offers this
/// process, and a mask naming only CPUs this machine lacks maps to 0.
pub(super) fn map_bits(system: usize, bits: u64) -> usize {
    let (mut out, mut i) = (0usize, 0u32);
    for b in 0..usize::BITS {
        if system >> b & 1 == 1 {
            if bits >> i & 1 == 1 {
                out |= 1 << b;
            }
            i += 1;
            if i >= 64 {
                break;
            }
        }
    }
    out
}

/// Inverse of `map_bits` for a mask read back from a process (for saving the
/// current affinity as a rule): positions within the system mask.
pub(super) fn unmap_bits(system: usize, mask: usize) -> u64 {
    let (mut out, mut i) = (0u64, 0u32);
    for b in 0..usize::BITS {
        if system >> b & 1 == 1 {
            if mask >> b & 1 == 1 && i < 64 {
                out |= 1 << i;
            }
            i += 1;
        }
    }
    out
}

fn masks(h: HANDLE) -> Option<(usize, usize)> {
    let (mut pm, mut sm) = (0usize, 0usize);
    (unsafe { GetProcessAffinityMask(h, &mut pm, &mut sm) } != 0).then_some((pm, sm))
}

/// Current affinity as rule bits (see `map_bits`), for menus and rules.
pub fn affinity_bits(pid: u32) -> Option<u64> {
    with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| masks(h).map(|(pm, sm)| unmap_bits(sm, pm))).flatten()
}

/// Toggles one logical CPU (rule-bit index) of a process; refuses to clear
/// the last one. Returns the new rule bits.
pub fn toggle_affinity_bit(pid: u32, bit: u8) -> Option<u64> {
    with_proc(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, |h| {
        let (pm, sm) = masks(h)?;
        let want = map_bits(sm, unmap_bits(sm, pm) ^ (1u64 << bit.min(63)));
        if want == 0 || unsafe { SetProcessAffinityMask64(h, want) } == 0 {
            return None;
        }
        Some(unmap_bits(sm, want))
    }).flatten()
}

/// Persistent-rule affinity, like `apply_priority`: Ok(changed) or Err.
pub fn apply_affinity(pid: u32, expected_name: &str, bits: u64) -> Result<bool, ()> {
    with_proc(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, |h| {
        if image_name(h).as_deref() != Some(expected_name.to_lowercase().as_str()) {
            return Err(());
        }
        let (pm, sm) = masks(h).ok_or(())?;
        let want = map_bits(sm, bits);
        if want == 0 {
            Err(()) // the rule names CPUs this machine does not offer the process
        } else if pm == want {
            Ok(false)
        } else if unsafe { SetProcessAffinityMask64(h, want) } != 0 {
            Ok(true)
        } else {
            Err(())
        }
    }).unwrap_or(Err(()))
}


#[cfg(test)]
mod tests {
    use super::{map_bits, unmap_bits};

    #[test]
    fn rule_bits_map_onto_the_system_mask() {
        assert_eq!(map_bits(0b1111, 0b0101), 0b0101);
        assert_eq!(map_bits(0b1010_1010, 0b0011), 0b0000_1010);
        assert_eq!(map_bits(0b1111, u64::MAX), 0b1111);
        assert_eq!(map_bits(0b11, 0b1100), 0, "CPUs this machine lacks");
        assert_eq!(unmap_bits(0b1010_1010, 0b1000_0010), 0b1001);
        assert_eq!(unmap_bits(0b1111, map_bits(0b1111, 0b1010)), 0b1010);
    }
}
