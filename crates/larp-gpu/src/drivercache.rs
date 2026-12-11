//! Trims cold NVIDIA, AMD, and Intel shader-cache mappings from the Windows working set.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

/// Looks for views on the startup cadence, then parks until pressure kicks.
const LOOKS: u32 = 5;
const PIECE: usize = 64 << 20;
const PAGE: usize = 4096;
/// Minimum interval between emergency UMA pressure trims (seconds).
const PRESSURE_COOLDOWN_SECS: u64 = 30;
/// Physical free RAM threshold below which UMA systems trim mapped driver caches (`2 GiB`).
pub(crate) const UMA_LOW_PHYS_BYTES: u64 = 2 << 30;

static STARTED: Once = Once::new();
static TRIM_MODE: AtomicBool = AtomicBool::new(false);
static KICK_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_KICK_MS: AtomicU64 = AtomicU64::new(0);
static START_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
static PRESSURE_GATE: Mutex<()> = Mutex::new(());
static PRESSURE_WAKE: Condvar = Condvar::new();

/// Seconds between looks and whether views are taken out; `None` off.
fn switch() -> Option<(u64, bool)> {
    let v = std::env::var("LARP_DRIVER_CACHE_TRIM").unwrap_or_else(|_| "1".to_owned());
    match v.trim() {
        "0" | "off" | "OFF" | "false" => None,
        "report" => Some((60, false)),
        "1" => Some((60, true)),
        s => s.parse::<u64>().ok().filter(|&n| n >= 2).map(|n| (n, true)),
    }
}

/// Whether a mapped file is a GPU driver shader cache by its NT object path
/// (`\NVIDIA\DXCache\`, `\AMD\DxCache\`, `\AMD\DxcCache\`, `\AMD\GLCache\`,
/// `\Intel\ShaderCache\`, `\Intel\D3DCache\`).
fn is_driver_cache(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [
        "\\nvidia\\dxcache\\",
        "\\amd\\dxcache\\",
        "\\amd\\dxccache\\",
        "\\amd\\glcache\\",
        "\\intel\\shadercache\\",
        "\\intel\\d3dcache\\",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Called from periodic host maintenance. Scans and trims on its own worker.
pub(crate) fn start() {
    STARTED.call_once(|| {
        let Some((every, trim)) = switch() else {
            return;
        };
        TRIM_MODE.store(trim, Ordering::Relaxed);
        let _ = START_EPOCH.get_or_init(Instant::now);
        if let Err(error) = std::thread::Builder::new()
            .name("larp-driver-cache".into())
            .spawn(move || run(every, trim))
        {
            tracing::warn!(%error, "could not start the driver cache trimmer");
        }
    });
}

/// Decides cleanly whether a UMA physical-RAM pressure signal should wake the
/// trimmer, enforcing [`UMA_LOW_PHYS_BYTES`] and [`PRESSURE_COOLDOWN_SECS`].
fn should_kick_for_pressure(
    avail_phys_bytes: u64,
    now_ms: u64,
    last_kick_ms: &AtomicU64,
) -> bool {
    if avail_phys_bytes >= UMA_LOW_PHYS_BYTES {
        return false;
    }
    let cooldown_ms = PRESSURE_COOLDOWN_SECS * 1000;
    let prev = last_kick_ms.load(Ordering::Relaxed);
    if prev != 0 && now_ms.saturating_sub(prev) < cooldown_ms {
        return false;
    }
    last_kick_ms
        .compare_exchange(prev, now_ms.max(1), Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
}

/// Wakes the background trimmer immediately when physical free RAM drops below
/// [`UMA_LOW_PHYS_BYTES`] on a UMA/APU system, rate-limited by [`PRESSURE_COOLDOWN_SECS`].
pub(crate) fn kick_under_pressure(avail_phys_bytes: u64) {
    if !TRIM_MODE.load(Ordering::Relaxed) {
        return;
    }
    let now_ms = START_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64;
    if !should_kick_for_pressure(avail_phys_bytes, now_ms, &LAST_KICK_MS) {
        return;
    }
    KICK_PENDING.store(true, Ordering::Release);
    PRESSURE_WAKE.notify_all();
}

#[derive(Clone, PartialEq, Eq)]
struct CacheView {
    base: usize,
    len: usize,
    path: String,
}

fn trim_sweep(done: &mut Vec<CacheView>, trim: bool, reason: &str) {
    let t0 = Instant::now();
    let views = find();
    done.retain(|view| views.contains(view));
    let mapped: u64 = views.iter().map(|v| v.len as u64).sum();
    let fresh: Vec<_> = views.iter().filter(|v| !done.contains(v)).collect();
    // `resident()` issues hundreds of `K32QueryWorkingSetEx` syscalls across
    // gigabytes of DXCache mappings, holding the process working-set lock
    // for ~15-19 seconds per look. Only query working-set residency in
    // diagnostic `report` mode where no trimming occurs.
    let back: u64 = if !trim {
        done.iter().map(|v| resident(v.base, v.len)).sum()
    } else {
        0
    };
    let before: u64 = if !trim {
        fresh.iter().map(|v| resident(v.base, v.len)).sum()
    } else {
        0
    };
    let mut skipped = 0;
    if trim && !fresh.is_empty() {
        for &view in &fresh {
            let missed = take_out(view);
            skipped += missed;
            if missed == 0 {
                done.push(view.clone());
            }
        }
    }
    let mb = |b: u64| b >> 20;
    tracing::info!(
        "driver shader cache (LARP_DRIVER_CACHE_TRIM, {reason}): {} views of {} MB mapped; new views {} \
         {}; pieces skipped as the range was no longer that view {} (must be 0); {} ms",
        views.len(),
        mb(mapped),
        fresh.len(),
        if trim {
            if fresh.is_empty() {
                "already trimmed".to_owned()
            } else {
                "trimmed from working set".to_owned()
            }
        } else {
            format!(
                "with {} MB in the working set (report: left in); earlier views {} MB resident",
                mb(before),
                mb(back),
            )
        },
        skipped,
        t0.elapsed().as_millis(),
    );
}

fn run(every: u64, trim: bool) {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_IDLE,
    };
    // SAFETY: sets the priority of this background maintenance worker to IDLE
    // so VirtualQuery / VirtualUnlock address-space walks never preempt title
    // or D3D12 threads on 6C/12T CPUs.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE);
    }
    let mut done: Vec<CacheView> = Vec::new();
    for look in 1..=LOOKS {
        let wait_guard = PRESSURE_GATE.lock().unwrap_or_else(|e| e.into_inner());
        let _ = PRESSURE_WAKE
            .wait_timeout_while(wait_guard, Duration::from_secs(every), |_| {
                !KICK_PENDING.load(Ordering::Acquire)
            });
        let pressure = KICK_PENDING.swap(false, Ordering::AcqRel);
        let reason = if pressure {
            format!("look {look}/{LOOKS}, uma-pressure")
        } else {
            format!("look {look}/{LOOKS}")
        };
        trim_sweep(&mut done, trim, &reason);
    }
    if !trim {
        return;
    }
    loop {
        let wait_guard = PRESSURE_GATE.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = PRESSURE_WAKE.wait_while(wait_guard, |_| !KICK_PENDING.load(Ordering::Acquire));
        KICK_PENDING.store(false, Ordering::Release);
        trim_sweep(&mut done, true, "uma-pressure");
    }
}

fn query(at: usize) -> Option<windows_sys::Win32::System::Memory::MEMORY_BASIC_INFORMATION> {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    (unsafe { VirtualQuery(at as *const _, &mut m, size_of_val(&m)) } != 0).then_some(m)
}

fn mapped_path(at: usize) -> Option<String> {
    use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut name = [0u16; 1024];
    // SAFETY: queries a mapping in this process and writes at most name.len() words.
    let n = unsafe {
        K32GetMappedFileNameW(
            GetCurrentProcess(),
            at as *const _,
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    (n > 0 && (n as usize) < name.len()).then(|| String::from_utf16_lossy(&name[..n as usize]))
}

/// Jumps to the end of the contiguous allocation sharing `alloc_base` starting
/// at `from` in O(log N) `VirtualQuery` calls via galloping + binary search.
/// Avoids walking tens of thousands of 4KB/64KB sub-regions inside fragmented
/// `MEM_PRIVATE` game arenas or 16 GB DXCache `MEM_MAPPED` views (cut `find()`
/// from ~80,000 ms / 35% kernel CPU down to <50 ms).
fn skip_allocation(alloc_base: usize, from: usize) -> usize {
    let mut lo = from;
    let mut step = 64usize << 10; // start at 64 KiB
    let mut hi: Option<usize> = None;
    while let Some(probe) = lo.checked_add(step) {
        if let Some(m) = query(probe)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            step = step.saturating_mul(2).min(1usize << 30);
        } else {
            hi = Some(probe);
            break;
        }
    }
    let Some(mut hi) = hi else {
        return lo;
    };
    while lo < hi {
        let mid = lo + ((hi - lo) / 2);
        let aligned = mid & !(PAGE - 1);
        if aligned <= lo {
            if let Some(m) = query(lo)
                && m.AllocationBase as usize == alloc_base
            {
                lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
            }
            break;
        }
        if let Some(m) = query(aligned)
            && m.AllocationBase as usize == alloc_base
        {
            lo = (m.BaseAddress as usize).saturating_add(m.RegionSize);
        } else {
            hi = aligned;
        }
    }
    lo
}

/// The views of the driver's shader cache in the process.
fn find() -> Vec<CacheView> {
    use windows_sys::Win32::System::Memory::MEM_MAPPED;
    const MIN_CACHE_REGION: usize = 4 << 20;
    let mut views = Vec::new();
    let mut at = 0usize;
    let mut steps = 0u32;
    while let Some(m) = query(at) {
        let base = m.BaseAddress as usize;
        let mut next = base.checked_add(m.RegionSize);
        if m.Type == MEM_MAPPED {
            // One entry per view: its first region (a view's regions share its allocation base).
            // Compute the full view span in O(log N) before invoking `K32GetMappedFileNameW`
            // (kernel path lookup), so even if a large DXCache view's first page has a distinct
            // protection (<4 MiB first region) we still detect the full multi-GB view.
            let alloc = m.AllocationBase as usize;
            if alloc == base {
                let len = view_len(base);
                if len >= MIN_CACHE_REGION
                    && let Some(path) = mapped_path(base).filter(|p| is_driver_cache(p))
                {
                    views.push(CacheView { base, len, path });
                }
                if len > 0 {
                    next = base.checked_add(len);
                }
            } else if alloc != 0 {
                let end = skip_allocation(alloc, base.saturating_add(m.RegionSize));
                if end > base {
                    next = Some(end);
                }
            }
        } else if !m.AllocationBase.is_null() {
            // Skip entire MEM_PRIVATE / MEM_IMAGE reservations in O(log N) instead
            // of stepping through every 4KB/64KB guarded sub-region of game memory.
            let end = skip_allocation(m.AllocationBase as usize, base.saturating_add(m.RegionSize));
            if end > base {
                next = Some(end);
            }
        }
        steps = steps.wrapping_add(1);
        if steps.is_multiple_of(128) {
            std::thread::sleep(Duration::from_millis(1));
        }
        match next {
            Some(n) if n > at => at = n,
            _ => break,
        }
    }
    views
}

/// The length of the view at `base`: its regions while they share it as
/// their allocation base (O(log N) via [`skip_allocation`]).
fn view_len(base: usize) -> usize {
    let Some(m) = query(base) else {
        return 0;
    };
    if m.AllocationBase as usize != base {
        return 0;
    }
    let end = skip_allocation(base, (m.BaseAddress as usize).saturating_add(m.RegionSize));
    end.saturating_sub(base)
}

/// Whether `at` still lies in a mapped view whose allocation base is `base`.
fn still_view(base: usize, at: usize) -> bool {
    query(at).is_some_and(|m| {
        m.Type == windows_sys::Win32::System::Memory::MEM_MAPPED
            && m.AllocationBase as usize == base
    })
}

/// Bytes of `[base, base + len)` in the working set, by `QueryWorkingSetEx`
/// a piece at a time with a 1 ms pause between.
fn resident(base: usize, len: usize) -> u64 {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut q: Vec<[usize; 2]> = Vec::with_capacity(PIECE / PAGE);
    let mut pages = 0u64;
    let mut at = base;
    while at < base + len {
        let n = PIECE.min(base + len - at);
        q.clear();
        q.extend((0..n / PAGE).map(|i| [at + i * PAGE, 0]));
        // SAFETY: our own process; `q` holds that many entries of two words
        // (address, attributes), as the call's structure is laid out.
        if unsafe {
            K32QueryWorkingSetEx(
                GetCurrentProcess(),
                q.as_mut_ptr().cast(),
                size_of_val(&q[..]) as u32,
            )
        } != 0
        {
            pages += q.iter().filter(|e| e[1] & 1 != 0).count() as u64;
        }
        at += n;
        std::thread::sleep(Duration::from_millis(1));
    }
    pages * PAGE as u64
}

/// Takes `[base, base + len)` out of the working set, [`PIECE`] bytes at a
/// time with 2 ms between, each piece only while the range is still that
/// view. Returns the pieces skipped (must be 0).
fn take_out(view: &CacheView) -> u64 {
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    let mut at = view.base;
    let end = view.base + view.len;
    let mut skipped = 0;
    while at < end {
        let n = PIECE.min(end - at);
        if !still_view(view.base, at)
            || !still_view(view.base, at + n - 1)
            || mapped_path(at).as_deref() != Some(view.path.as_str())
        {
            skipped += (end - at).div_ceil(PIECE) as u64;
            break;
        }
        // SAFETY: a view of the process's own, checked just above; on memory
        // that is not locked the call fails with ERROR_NOT_LOCKED and has
        // taken the pages out of the working set.
        unsafe { VirtualUnlock(at as *const _, n) };
        at += n;
        std::thread::sleep(Duration::from_millis(2));
    }
    skipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_driver_cache() {
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DXCache\408da91c99a368bd.nvph"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\NVIDIA\DxCache\0002a91c.nvph"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\AMD\DxCache\a91c99a368bd.bin"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\AMD\DxcCache\0002a91c.bin"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\AMD\GLCache\0002a91c.bin"
        ));
        assert!(is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\LocalLow\Intel\ShaderCache\0002a91c.bin"
        ));
        assert!(!is_driver_cache(
            r"\Device\HarddiskVolume3\Users\x\AppData\Local\D3DSCache\31ef\a.dxcache-shm"
        ));
    }

    #[test]
    fn uma_pressure_gate_throttles_repeat_kicks() {
        let last = AtomicU64::new(0);
        assert!(!should_kick_for_pressure(UMA_LOW_PHYS_BYTES, 1_000, &last));
        assert!(!should_kick_for_pressure(UMA_LOW_PHYS_BYTES + 1, 1_000, &last));
        assert!(should_kick_for_pressure(UMA_LOW_PHYS_BYTES - 1, 1_000, &last));
        assert!(!should_kick_for_pressure(UMA_LOW_PHYS_BYTES - 1, 10_000, &last));
        assert!(should_kick_for_pressure(
            UMA_LOW_PHYS_BYTES - 1,
            1_000 + PRESSURE_COOLDOWN_SECS * 1000,
            &last
        ));
    }
}
