//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);
/// Final spin-wait margin before a frame-wait deadline (`1.5 ms`), absorbing
/// Windows `sleep()` timer overshoot (~0.5–1.5 ms) for smooth 30/40/60 FPS cap
/// frame pacing.
const SPIN_MARGIN: Duration = Duration::from_micros(1500);

/// Splits a wait duration into `(coarse_sleep, spin_tail)`: sleeps up to
/// [`SPIN_MARGIN`] before the deadline and spins the remaining tail.
fn sleep_spin_split(wait: Duration) -> (Duration, Duration) {
    if wait.is_zero() {
        return (Duration::ZERO, Duration::ZERO);
    }
    if wait > SPIN_MARGIN {
        (wait - SPIN_MARGIN, SPIN_MARGIN)
    } else {
        (Duration::ZERO, wait)
    }
}

/// Threshold above which a waitable timer + spin tail is preferable to a pure spin.
const HIGH_RES_TIMER_GRANULARITY: Duration = Duration::from_micros(250);

struct HighResTimer(windows_sys::Win32::Foundation::HANDLE);

impl Drop for HighResTimer {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle was created by `CreateWaitableTimerExW` and is owned solely by this TLS slot.
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

thread_local! {
    static WAITABLE_TIMER: std::cell::RefCell<Option<HighResTimer>> = const { std::cell::RefCell::new(None) };
}

/// Sleeps for `coarse` using a thread-local Windows high-resolution waitable timer
/// (`CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`) when available, falling back to `std::thread::sleep`.
fn sleep_coarse(coarse: Duration) {
    if coarse < HIGH_RES_TIMER_GRANULARITY {
        return;
    }
    let ticks_100ns = (coarse.as_nanos() / 100).min(i64::MAX as u128) as i64;
    if ticks_100ns <= 0 {
        return;
    }
    let used_hires = WAITABLE_TIMER
        .try_with(|slot| {
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::System::Threading::{
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE,
                SetWaitableTimer, WaitForSingleObject,
            };
            // `TIMER_MODIFY_STATE | SYNCHRONIZE` = 0x0002 | 0x0010_0000 = 0x0010_0002.
            const TIMER_WAIT_ACCESS: u32 = 0x0010_0002;
            let mut slot = slot.borrow_mut();
            let timer = slot.get_or_insert_with(|| {
                // SAFETY: anonymous manual/auto-reset waitable timer owned by this thread.
                let mut handle = unsafe {
                    CreateWaitableTimerExW(
                        std::ptr::null(),
                        std::ptr::null(),
                        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                        TIMER_WAIT_ACCESS,
                    )
                };
                if handle.is_null() {
                    // Fallback to standard unnamed waitable timer if pre-1803 Windows refuses the flag.
                    handle = unsafe {
                        CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), 0, TIMER_WAIT_ACCESS)
                    };
                }
                HighResTimer(handle)
            });
            if timer.0.is_null() {
                return false;
            }
            let due = -ticks_100ns;
            // SAFETY: `timer.0` is valid and `due` is a relative negative 100ns interval.
            let armed = unsafe {
                SetWaitableTimer(timer.0, &due, 0, None, std::ptr::null(), 0) != 0
            };
            if !armed {
                return false;
            }
            unsafe { WaitForSingleObject(timer.0, INFINITE) == WAIT_OBJECT_0 }
        })
        .unwrap_or(false);
    if !used_hires {
        std::thread::sleep(coarse);
    }
}

/// Hybrid high-resolution waitable timer + `SPIN_MARGIN` spin tail wait; returns
/// immediately when `wait` is zero.
fn sleep_then_spin(wait: Duration) {
    if wait.is_zero() {
        return;
    }
    let Some(deadline) = Instant::now().checked_add(wait) else {
        return;
    };
    let (coarse, _) = sleep_spin_split(wait);
    if !coarse.is_zero() {
        sleep_coarse(coarse);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);
/// Live `frame_rate` override from F10 (`larp_hle::settings::asking`, issue #219):
/// `(interval_us, until_frame)`. When the title commits a live `frame_rate` change,
/// its `frame_settings_apply_display_q` reads the previous value and calls
/// `SetFrameIntervalX` with the stale interval right before committing the new
/// block. Applying the new interval immediately and correcting any stale
/// `SetFrameIntervalX` during that commit window eliminates the 1-change lag.
static LIVE_OVERRIDE_US: AtomicU64 = AtomicU64::new(0);
static LIVE_OVERRIDE_UNTIL: AtomicU64 = AtomicU64::new(0);
/// Persistent host frame-rate override: `0` = follow title `SetFrameIntervalX`,
/// `u64::MAX` = uncapped (no frame wait sleep), otherwise target interval in us.
static HOST_OVERRIDE_US: AtomicU64 = AtomicU64::new(0);

/// Sets a persistent host frame-rate override (`None` restores title control,
/// `Some(0)` uncaps frame waits, `Some(fps)` paces at `fps`).
pub fn set_host_fps_override(fps: Option<u32>) {
    let encoded = match fps {
        None => 0,
        Some(0) => u64::MAX,
        Some(fps) => (1_000_000u64 + u64::from(fps) / 2) / u64::from(fps),
    };
    HOST_OVERRIDE_US.store(encoded, Ordering::Release);
    match encoded {
        0 => {}
        u64::MAX => {
            tracing::info!("frame interval: uncapped (host override)");
            set_clock_interval(Duration::ZERO);
        }
        us => {
            let interval = Duration::from_micros(us);
            tracing::info!(?interval, "frame interval: applied persistent host fps cap");
            set_clock_interval(interval);
        }
    }
}

/// Applies a live `frame_rate` cap from the layer's F10 settings menu immediately
/// and shields the clock against the title's stale `SetFrameIntervalX` calls
/// emitted during the same settings commit (#219).
pub fn apply_live_fps(fps: Option<u32>) {
    let Some(fps) = fps else {
        LIVE_OVERRIDE_US.store(0, Ordering::Relaxed);
        LIVE_OVERRIDE_UNTIL.store(0, Ordering::Relaxed);
        return;
    };
    let us = if fps == 0 {
        u64::MAX
    } else {
        (1_000_000u64 + u64::from(fps) / 2) / u64::from(fps)
    };
    let until = FRAME.load(Ordering::Relaxed).saturating_add(4);
    LIVE_OVERRIDE_US.store(us, Ordering::Relaxed);
    LIVE_OVERRIDE_UNTIL.store(until, Ordering::Release);
    let interval = if us == u64::MAX {
        Duration::ZERO
    } else {
        Duration::from_micros(us)
    };
    tracing::info!(fps, ?interval, "frame interval: applied live frame_rate setting");
    set_clock_interval(interval);
}

fn set_clock_interval(interval: Duration) {
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
}

fn effective_interval_us(asked_us: u32) -> Duration {
    let override_us = LIVE_OVERRIDE_US.load(Ordering::Relaxed);
    if override_us != 0 && FRAME.load(Ordering::Relaxed) <= LIVE_OVERRIDE_UNTIL.load(Ordering::Acquire) {
        return if override_us == u64::MAX {
            Duration::ZERO
        } else {
            Duration::from_micros(override_us)
        };
    }
    if override_us != 0 {
        LIVE_OVERRIDE_US.store(0, Ordering::Relaxed);
    }
    match HOST_OVERRIDE_US.load(Ordering::Acquire) {
        0 => match asked_us {
            0 => SIXTIETH,
            us => Duration::from_micros(u64::from(us)),
        },
        u64::MAX => Duration::ZERO,
        us => Duration::from_micros(us),
    }
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let interval = effective_interval_us(length);
    tracing::info!(?interval, asked_us = length, "frame interval: asked by the title");
    set_clock_interval(interval);
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Active target FPS derived from the active frame clock interval (`None` if uncapped).
pub(crate) fn current_target_fps() -> Option<u32> {
    let us = clock().as_ref().map(|c| c.interval.as_micros() as u64).unwrap_or(0);
    if us == 0 {
        return None;
    }
    Some(((1_000_000 + us / 2) / us).clamp(20, 240) as u32)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), how long until it, and the active interval.
fn next_tick(kind: u32) -> (u64, Duration, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    if c.interval.is_zero() {
        let tick = last(kind).load(Ordering::Relaxed) + 1;
        return (tick, Duration::ZERO, Duration::ZERO);
    }
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
        c.interval,
    )
}

/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    if HOST_OVERRIDE_US.load(Ordering::Acquire) == u64::MAX {
        let _timed = crate::framewaits::call(if timeout_ms == 0 {
            crate::framewaits::Call::EventPoll
        } else {
            crate::framewaits::Call::EventWait
        });
        #[cfg_attr(not(feature = "diagnostics"), allow(unused_variables))]
        let tick = last(kind).fetch_add(1, Ordering::Relaxed) + 1;
        #[cfg(feature = "diagnostics")]
        {
            use crate::copystat::{C, add};
            add(C::PaceWaits, 1);
        }
        if origin {
            let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
            larp_tracy::frame_mark_named!("title frame (origin event)");
            crate::host::tick();
            crate::stall::start();
            crate::reflex::submit_begin();
            if !token.is_null() {
                // SAFETY: checked non-null; the title passes its token.
                unsafe { token.write(frame) };
            }
        }
        #[cfg(feature = "diagnostics")]
        tracing::trace!(
            kind,
            timeout_ms,
            flags,
            hr = S_OK,
            tick,
            wait_us = 0u64,
            frame = current(),
            "frame wait: uncapped"
        );
        return S_OK;
    }
    let (mut tick, mut wait, active_interval) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if limit < active_interval {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    if limit >= wait
        && tick > last(kind).load(Ordering::Relaxed) + 1
    {
        tick -= 1;
        wait = Duration::ZERO;
    }
    crate::framewaits::slept(wait.min(limit).as_micros() as u64);
    let hr = if wait > limit {
        sleep_then_spin(limit);
        TIMEOUT
    } else {
        sleep_then_spin(wait);
        last(kind).fetch_max(tick, Ordering::Relaxed);
        S_OK
    };
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn sleep_spin_split_keeps_zero_overhead_and_caps_spin_tail_at_1500us() {
        assert_eq!(sleep_spin_split(Duration::ZERO), (Duration::ZERO, Duration::ZERO));
        assert_eq!(
            sleep_spin_split(Duration::from_micros(500)),
            (Duration::ZERO, Duration::from_micros(500))
        );
        assert_eq!(
            sleep_spin_split(Duration::from_micros(1500)),
            (Duration::ZERO, Duration::from_micros(1500))
        );
        assert_eq!(
            sleep_spin_split(Duration::from_micros(1501)),
            (Duration::from_micros(1), Duration::from_micros(1500))
        );
        assert_eq!(
            sleep_spin_split(SIXTIETH),
            (Duration::from_micros(16_667 - 1500), Duration::from_micros(1500))
        );

        let t0 = Instant::now();
        sleep_then_spin(Duration::ZERO);
        assert!(t0.elapsed() < Duration::from_millis(5));

        sleep_then_spin(Duration::MAX);
    }

    #[test]
    fn live_fps_override_absorbs_stale_title_set_interval_during_commit() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_host_fps_override(None);
        let saved_frame = FRAME.load(Ordering::Relaxed);
        FRAME.store(100, Ordering::Relaxed);

        // Live 30 -> 60 change: stale 33.333ms from the title during commit is overridden to 16.667ms.
        apply_live_fps(Some(60));
        assert_eq!(effective_interval_us(33_333), Duration::from_micros(16_667));
        // Live 60 -> 30 change: stale 16.667ms is overridden to 33.333ms.
        apply_live_fps(Some(30));
        assert_eq!(effective_interval_us(16_667), Duration::from_micros(33_333));
        // Once the commit window passes, the title's own SetFrameIntervalX takes effect normally.
        FRAME.store(105, Ordering::Relaxed);
        assert_eq!(effective_interval_us(25_000), Duration::from_micros(25_000));

        apply_live_fps(None);
        FRAME.store(saved_frame, Ordering::Relaxed);
    }

    #[test]
    fn host_fps_override_supports_high_refresh_and_uncapped() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        apply_live_fps(None);
        set_host_fps_override(Some(75));
        assert_eq!(effective_interval_us(16_667), Duration::from_micros(13_333));
        set_host_fps_override(Some(0));
        assert_eq!(effective_interval_us(16_667), Duration::ZERO);
        set_host_fps_override(None);
        assert_eq!(effective_interval_us(0), SIXTIETH);
        assert_eq!(effective_interval_us(16_667), Duration::from_micros(16_667));
    }
}
