//! Hybrid CPU topology scheduling (`GetSystemCpuSetInformation` /
//! `SetThreadSelectedCpuSets`) for separating main frame/render threads
//! onto performance cores (e.g. AMD Zen 5 / Intel P-cores) and background
//! streaming decompression onto dense/efficiency cores (e.g. Zen 5c / E-cores).
//!
//! Opt out anytime with `LARP_HYBRID_PIN=0`. No-op on uniform CPUs or older OSes.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tiers {
    heterogeneous: bool,
}

#[derive(Default)]
struct CpuPartition {
    perf_ids: Vec<u32>,
    dense_ids: Vec<u32>,
}

/// Partitions `(cpu_set_id, efficiency_class, scheduling_class)` records into
/// `(perf_ids, dense_ids)` only when the processor exposes heterogeneous tiers.
pub(crate) fn partition_tiers(records: &[(u32, u8, u8)]) -> (Vec<u32>, Vec<u32>) {
    if records.len() < 4 {
        return (Vec::new(), Vec::new());
    }
    let min_eff = records.iter().map(|r| r.1).min().unwrap_or(0);
    let max_eff = records.iter().map(|r| r.1).max().unwrap_or(0);
    if max_eff > min_eff {
        let mut perf = Vec::new();
        let mut dense = Vec::new();
        for &(id, eff, _) in records {
            if eff == max_eff {
                perf.push(id);
            } else {
                dense.push(id);
            }
        }
        if !perf.is_empty() && !dense.is_empty() {
            return (perf, dense);
        }
    }

    let min_sched = records.iter().map(|r| r.2).min().unwrap_or(0);
    let max_sched = records.iter().map(|r| r.2).max().unwrap_or(0);
    if max_sched > min_sched {
        // Ryzen AI hybrid CPUs (Zen 5 + Zen 5c) expose multiple CPPC SchedulingClass
        // values; put at least the upper half / top preferred CPUs in `perf`.
        let mut sorted: Vec<u8> = records.iter().map(|r| r.2).collect();
        sorted.sort_unstable();
        let pivot = sorted[sorted.len() / 2].max(min_sched + 1);
        let mut perf = Vec::new();
        let mut dense = Vec::new();
        for &(id, _, sched) in records {
            if sched >= pivot {
                perf.push(id);
            } else {
                dense.push(id);
            }
        }
        if perf.len() >= 2 && dense.len() >= 2 {
            return (perf, dense);
        }
    }

    (Vec::new(), Vec::new())
}

#[cfg(windows)]
mod win {
    use super::{CpuPartition, partition_tiers};
    use std::ffi::{CStr, c_void};
    use std::sync::OnceLock;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SystemCpuSetInfo {
        size: u32,
        kind: u32,
        id: u32,
        group: u16,
        logical_processor_index: u8,
        core_index: u8,
        last_level_cache_index: u8,
        numa_node_index: u8,
        efficiency_class: u8,
        all_flags: u8,
        scheduling_class_or_reserved: u32,
        allocation_tag: u64,
    }

    const _: () = {
        assert!(std::mem::size_of::<SystemCpuSetInfo>() == 32);
    };

    type GetCpuSetsFn = unsafe extern "system" fn(*mut u8, u32, *mut u32, *mut c_void, u32) -> i32;
    type SetSelectedFn = unsafe extern "system" fn(*mut c_void, *const u32, u32) -> i32;
    type GetModuleHandleAFn = unsafe extern "system" fn(*const i8) -> *mut c_void;
    type GetProcAddressFn = unsafe extern "system" fn(*mut c_void, *const i8) -> *mut c_void;
    type GetCurrentThreadFn = unsafe extern "system" fn() -> *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lpModuleName: *const i8) -> *mut c_void;
        fn GetProcAddress(hModule: *mut c_void, lpProcName: *const i8) -> *mut c_void;
        fn GetCurrentThread() -> *mut c_void;
    }

    fn proc(name: &CStr) -> Option<*mut c_void> {
        let _keep: (GetModuleHandleAFn, GetProcAddressFn, GetCurrentThreadFn) =
            (GetModuleHandleA, GetProcAddress, GetCurrentThread);
        // SAFETY: `kernel32.dll` is always loaded in Win32 processes; `name` is NUL-terminated.
        let k32 = unsafe { GetModuleHandleA(c"kernel32.dll".as_ptr()) };
        if k32.is_null() {
            return None;
        }
        let ptr = unsafe { GetProcAddress(k32, name.as_ptr()) };
        (!ptr.is_null()).then_some(ptr)
    }

    fn set_fn() -> Option<SetSelectedFn> {
        static FN: OnceLock<Option<usize>> = OnceLock::new();
        let addr = (*FN.get_or_init(|| proc(c"SetThreadSelectedCpuSets").map(|p| p as usize)))?;
        // SAFETY: verified non-null `SetThreadSelectedCpuSets` export from kernel32.dll.
        Some(unsafe { std::mem::transmute::<usize, SetSelectedFn>(addr) })
    }

    pub(super) fn detect() -> CpuPartition {
        let Some(get_addr) = proc(c"GetSystemCpuSetInformation") else {
            return CpuPartition::default();
        };
        // SAFETY: verified non-null `GetSystemCpuSetInformation` export from kernel32.dll.
        let get_fn: GetCpuSetsFn = unsafe { std::mem::transmute(get_addr) };
        let mut needed = 0u32;
        // SAFETY: probing required buffer size with null buffer.
        unsafe {
            let _ = get_fn(std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut(), 0);
        }
        if needed < 32 || needed > (4 << 20) {
            return CpuPartition::default();
        }
        let mut buf = vec![0u8; needed as usize];
        let mut written = 0u32;
        // SAFETY: valid writable buffer of `needed` bytes.
        let ok = unsafe {
            get_fn(buf.as_mut_ptr(), needed, &mut written, std::ptr::null_mut(), 0)
        };
        if ok == 0 || written < 32 {
            return CpuPartition::default();
        }
        let mut records = Vec::new();
        let mut offset = 0usize;
        let limit = (written as usize).min(buf.len());
        while offset + 8 <= limit {
            let size = u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap_or([0; 4])) as usize;
            let kind = u32::from_le_bytes(buf[offset + 4..offset + 8].try_into().unwrap_or([0; 4]));
            if size < 8 || offset + size > limit {
                break;
            }
            if kind == 0 && size >= std::mem::size_of::<SystemCpuSetInfo>() {
                // SAFETY: `offset + size <= limit` and size >= 32; unaligned read is valid for POD bytes.
                let info = unsafe { buf.as_ptr().add(offset).cast::<SystemCpuSetInfo>().read_unaligned() };
                let sched = (info.scheduling_class_or_reserved & 0xFF) as u8;
                records.push((info.id, info.efficiency_class, sched));
            }
            offset += size;
        }
        let (perf_ids, dense_ids) = partition_tiers(&records);
        if !perf_ids.is_empty() && !dense_ids.is_empty() {
            tracing::info!(
                perf_threads = perf_ids.len(),
                dense_threads = dense_ids.len(),
                "hybrid CPU scheduling: active (Zen 5/P-core vs Zen 5c/E-core)"
            );
        }
        CpuPartition { perf_ids, dense_ids }
    }

    pub(super) fn apply(ids: &[u32]) {
        if ids.is_empty() {
            return;
        }
        let Some(f) = set_fn() else {
            return;
        };
        // SAFETY: `GetCurrentThread()` pseudo-handle and `ids` live for this call.
        unsafe {
            let _ = f(GetCurrentThread(), ids.as_ptr(), ids.len() as u32);
        }
    }
}

#[cfg(not(windows))]
mod win {
    use super::CpuPartition;
    pub(super) fn detect() -> CpuPartition {
        CpuPartition::default()
    }
    pub(super) fn apply(_ids: &[u32]) {}
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !std::env::var("LARP_HYBRID_PIN")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
    })
}

fn partition() -> &'static CpuPartition {
    static PART: OnceLock<CpuPartition> = OnceLock::new();
    PART.get_or_init(|| {
        if !enabled() {
            return CpuPartition::default();
        }
        win::detect()
    })
}

/// Gives Windows a scheduler hint preferring highest-clock performance cores
/// (e.g. Ryzen Zen 5 or Intel P-cores) on heterogeneous CPUs.
pub fn prefer_performance_cores() {
    let p = partition();
    if !p.perf_ids.is_empty() {
        win::apply(&p.perf_ids);
    }
}

/// Gives Windows a scheduler hint preferring dense/efficiency cores
/// (e.g. Ryzen Zen 5c or Intel E-cores) so decompression never stalls frame submission.
pub fn prefer_efficiency_cores() {
    let p = partition();
    if !p.dense_ids.is_empty() {
        win::apply(&p.dense_ids);
    }
}

/// Returns whether this CPU exposes separate performance and dense/efficiency tiers.
pub fn is_heterogeneous() -> bool {
    let p = partition();
    !p.perf_ids.is_empty() && !p.dense_ids.is_empty()
}

#[allow(dead_code)]
fn _keep_tiers_used() -> Tiers {
    Tiers { heterogeneous: is_heterogeneous() }
}

#[cfg(test)]
mod tests {
    use super::partition_tiers;

    #[test]
    fn partitions_hybrid_efficiency_class_and_scheduling_class() {
        // Intel / EfficiencyClass split: 4 P-threads (eff 1) + 4 E-threads (eff 0).
        let eff = vec![
            (0x100, 1, 20), (0x101, 1, 20), (0x102, 1, 20), (0x103, 1, 20),
            (0x104, 0, 10), (0x105, 0, 10), (0x106, 0, 10), (0x107, 0, 10),
        ];
        let (p, d) = partition_tiers(&eff);
        assert_eq!(p, vec![0x100, 0x101, 0x102, 0x103]);
        assert_eq!(d, vec![0x104, 0x105, 0x106, 0x107]);

        // AMD Ryzen hybrid (Zen 5 + Zen 5c) SchedulingClass split with equal EfficiencyClass.
        let ryzen = vec![
            (0x200, 0, 200), (0x201, 0, 200), (0x202, 0, 190), (0x203, 0, 190),
            (0x204, 0, 120), (0x205, 0, 120), (0x206, 0, 100), (0x207, 0, 100),
        ];
        let (rp, rd) = partition_tiers(&ryzen);
        assert_eq!(rp.len(), 4);
        assert_eq!(rd.len(), 4);
        assert!(rp.contains(&0x200));
        assert!(rd.contains(&0x207));

        // Uniform CPU stays unpinned (both empty).
        let uniform = vec![(0, 0, 100); 12];
        assert_eq!(partition_tiers(&uniform), (Vec::new(), Vec::new()));
    }
}
