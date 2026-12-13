//! The DXGI side of the device: one adapter with one output, reached from
//! the device by interface query. Tables follow the PC interfaces' order
//! (IUnknown, the object methods, then each interface's methods).
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use crate::object::{
    self, ADAPTER, DXGI_DEVICE, E_INVALIDARG, FACTORY, HRESULT, Iid, MORE_DATA, NOT_FOUND, OUTPUT,
    Object, S_OK, Table, This, guid,
};

/// The DXGI device interfaces, base first (as on PC).
pub(crate) const DEVICE_IIDS: [Iid; 3] = [
    guid(
        0x54ec77fa,
        0x1377,
        0x44e6,
        [0x8c, 0x32, 0x88, 0xfd, 0x5f, 0x44, 0xc8, 0x4c],
    ),
    guid(
        0x77db970f,
        0x6276,
        0x48ba,
        [0xba, 0x28, 0x07, 0x01, 0x43, 0xb4, 0x39, 0x2c],
    ),
    guid(
        0x05008617,
        0xfbfd,
        0x4051,
        [0xa7, 0x90, 0x14, 0x48, 0x84, 0xb4, 0xf6, 0xa9],
    ),
];
const ADAPTER_IIDS: [Iid; 3] = [
    guid(
        0x2411e7e1,
        0x12ac,
        0x4ccf,
        [0xbd, 0x14, 0x97, 0x98, 0xe8, 0x53, 0x4d, 0xc0],
    ),
    guid(
        0x29038f61,
        0x3839,
        0x4626,
        [0x91, 0xfd, 0x08, 0x68, 0x79, 0x01, 0x1a, 0x05],
    ),
    guid(
        0x0aa1ae0a,
        0xfa0e,
        0x4b84,
        [0x86, 0x44, 0xe0, 0x5f, 0xf8, 0xe5, 0xac, 0xb5],
    ),
];
const FACTORY_IIDS: [Iid; 3] = [
    guid(
        0x7b7166ec,
        0x21c7,
        0x44ae,
        [0xb2, 0x1a, 0xc9, 0xae, 0x32, 0x1a, 0xe3, 0x69],
    ),
    guid(
        0x770aae78,
        0xf26f,
        0x4dba,
        [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    ),
    guid(
        0x50c83a1c,
        0xe072,
        0x4c48,
        [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0],
    ),
];
const OUTPUT_IIDS: [Iid; 1] = [guid(
    0xae02eedb,
    0xc735,
    0x4690,
    [0x8d, 0x52, 0x5a, 0x8d, 0xc2, 0x02, 0x13, 0xaa],
)];

static DEVICE: Object = Object::new(&DEVICE_FUNCTIONS);
static ADAPTER_OBJECT: Object = Object::new(&ADAPTER_FUNCTIONS);
static FACTORY_OBJECT: Object = Object::new(&FACTORY_FUNCTIONS);
static OUTPUT_OBJECT: Object = Object::new(&OUTPUT_FUNCTIONS);

pub(crate) fn device() -> This {
    &DEVICE
}

/// `found` if `iid` is one of `known`.
fn query(kind: usize, iid: *const Iid, known: &[Iid], found: This, out: *mut This) -> HRESULT {
    object::answer(kind, iid, object::is(iid, known).then_some(found), out)
}

/// The DXGI device also answers for the D3D12 device.
extern "system" fn device_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    if crate::device::is_device(iid) {
        return object::answer(DXGI_DEVICE, iid, Some(crate::device::device()), out);
    }
    query(DXGI_DEVICE, iid, &DEVICE_IIDS, this, out)
}
extern "system" fn device_parent(_: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(DXGI_DEVICE, iid, &ADAPTER_IIDS, &ADAPTER_OBJECT, out)
}
extern "system" fn device_adapter(_: This, out: *mut This) -> HRESULT {
    object::answer(DXGI_DEVICE, &ADAPTER_IIDS[0], Some(&ADAPTER_OBJECT), out)
}

extern "system" fn adapter_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(ADAPTER, iid, &ADAPTER_IIDS, this, out)
}
extern "system" fn adapter_parent(_: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(ADAPTER, iid, &FACTORY_IIDS, &FACTORY_OBJECT, out)
}
extern "system" fn adapter_outputs(_: This, index: u32, out: *mut This) -> HRESULT {
    if index != 0 {
        return NOT_FOUND;
    }
    object::answer(ADAPTER, &OUTPUT_IIDS[0], Some(&OUTPUT_OBJECT), out)
}

#[repr(C)]
struct AdapterDescription {
    name: [u16; 128],
    vendor: u32,
    device: u32,
    subsystem: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    luid: [u32; 2],
}
const _: () = assert!(size_of::<AdapterDescription>() == 0x130);

const AMD: u32 = 0x1002;

extern "system" fn adapter_description(_: This, out: *mut AdapterDescription) -> HRESULT {
    if out.is_null() {
        return E_INVALIDARG;
    }
    let (name, vendor, device, dedicated_video, dedicated_system, shared) = match host_adapter() {
        HostAdapter::Measured {
            name,
            vendor,
            device,
            dedicated_video,
            shared,
        } => (name, vendor, device, dedicated_video, 0, shared),
        // No host device probed yet (the title enumerated before creating
        // one, or the probe had no adapter to read): the title's own split,
        // the size a Series X reports, is the last resort, as v10.0.2 had it.
        HostAdapter::Unprobed => {
            let (gpu_optimal, standard) = crate::console::current().title_memory();
            (
                "larp console GPU".to_owned(),
                AMD,
                0,
                gpu_optimal,
                0,
                standard,
            )
        }
    };
    let mut name_field = [0; 128];
    // The adapter's name fits or is cut at 127 units, NUL-terminated either way.
    for (slot, unit) in name_field[..127].iter_mut().zip(name.encode_utf16()) {
        *slot = unit;
    }
    let description = AdapterDescription {
        name: name_field,
        vendor,
        device,
        subsystem: 0,
        revision: 0,
        dedicated_video_memory: dedicated_video.min(usize::MAX as u64) as usize,
        dedicated_system_memory: dedicated_system,
        shared_system_memory: shared.min(usize::MAX as u64) as usize,
        luid: [1, 0],
    };
    // SAFETY: checked non-null; the title passes room for the description.
    unsafe { out.write(description) };
    S_OK
}

/// The adapter the description tells the title of: the host's own, measured,
/// once the device guard probed one ([`crate::device_guard::current`]); a title
/// that queries before any device exists gets the console-sized fallback.
///
/// v10.0.2 and before handed every title a fictional `larp console GPU` of
/// vendor AMD with the title's Series X memory split, whatever card sat in the
/// machine: a title budgeted 10 GiB of dedicated memory on a 6 GiB card and
/// over-committed into driver resets. The title now sees the real adapter:
/// its name, its PCI vendor and device ids, its measured dedicated and shared
/// memory — the budget the title builds against is the one the card has.
enum HostAdapter {
    Measured {
        name: String,
        vendor: u32,
        device: u32,
        dedicated_video: u64,
        shared: u64,
    },
    Unprobed,
}

fn host_adapter() -> HostAdapter {
    let Some(profile) = crate::device_guard::current() else {
        return HostAdapter::Unprobed;
    };
    // The probe fell back to `Unknown D3D12 Adapter` (no adapter desc): that
    // profile is not a measurement, and a made-up vendor id would send the
    // title down a wrong vendor path; the console-sized fallback serves.
    if profile.adapter_name == "Unknown D3D12 Adapter" && profile.device_id == 0 {
        return HostAdapter::Unprobed;
    }
    HostAdapter::Measured {
        name: profile.adapter_name.clone(),
        vendor: profile.vendor.raw_id(),
        device: profile.device_id,
        dedicated_video: profile.dedicated_vram_bytes,
        shared: profile.shared_system_bytes,
    }
}

extern "system" fn factory_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(FACTORY, iid, &FACTORY_IIDS, this, out)
}
extern "system" fn factory_adapters(_: This, index: u32, out: *mut This) -> HRESULT {
    if index != 0 {
        return NOT_FOUND;
    }
    object::answer(FACTORY, &ADAPTER_IIDS[0], Some(&ADAPTER_OBJECT), out)
}

extern "system" fn output_query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(OUTPUT, iid, &OUTPUT_IIDS, this, out)
}
extern "system" fn output_parent(_: This, iid: *const Iid, out: *mut This) -> HRESULT {
    query(OUTPUT, iid, &ADAPTER_IIDS, &ADAPTER_OBJECT, out)
}

/// IUnknown 3, object 4, device 5 + 2 + 3.
static DEVICE_FUNCTIONS: Table<32> = {
    let mut f = object::missing_table::<DXGI_DEVICE, 32>();
    f[0] = device_query as *const ();
    f[6] = device_parent as *const (); // 0x30
    f[7] = device_adapter as *const (); // 0x38
    Table(f)
};

/// IUnknown 3, object 4, adapter 3 + 1 + 1.
static ADAPTER_FUNCTIONS: Table<24> = {
    let mut f = object::missing_table::<ADAPTER, 24>();
    f[0] = adapter_query as *const ();
    f[6] = adapter_parent as *const (); // 0x30
    f[7] = adapter_outputs as *const (); // 0x38
    f[8] = adapter_description as *const (); // 0x40
    Table(f)
};

/// IUnknown 3, object 4, factory 5 + 2 + 11.
static FACTORY_FUNCTIONS: Table<32> = {
    let mut f = object::missing_table::<FACTORY, 32>();
    f[0] = factory_query as *const ();
    f[7] = factory_adapters as *const (); // 0x38
    f[12] = factory_adapters as *const (); // 0x60, the same for version 1
    Table(f)
};

/// A display mode as the console lists it: size, refresh rate (numerator,
/// denominator), format, scanline order, scaling, flags.
#[repr(C)]
struct Mode {
    width: u32,
    height: u32,
    refresh: [u32; 2],
    format: u32,
    scanlines: u32,
    scaling: u32,
    flags: u32,
}
const _: () = assert!(size_of::<Mode>() == 32);

/// `user32`'s `EnumDisplaySettingsW` and the `DEVMODEW` it fills, as a
/// raw import: `larp-gpu` needs no new crate feature for one call, and the
/// struct is laid out exactly as Windows has it (220 bytes, `dmSize = 220`),
/// every field between named ones padding to the true offsets.
#[repr(C)]
struct DevMode {
    device_name: [u16; 32],
    spec_version: u16,
    driver_version: u16,
    size: u16,
    driver_extra: u16,
    fields: u32,
    /// The printer half's union (position, orientation, fixed output: 16
    /// bytes; the printer form is 8): never read here.
    union_: [u32; 4],
    color: u16,
    duplex: u16,
    y_resolution: u16,
    tt_option: u16,
    collate: u16,
    form_name: [u16; 32],
    log_pixels: u16,
    bits_per_pel: u32,
    pels_width: u32,
    pels_height: u32,
    display_flags: u32,
    display_frequency: u32,
    /// ICM, dither, reserved and panning fields, never read: padding to the
    /// 220 bytes `EnumDisplaySettingsW` requires of `dmSize`.
    rest: [u8; 32],
}
const _: () = assert!(size_of::<DevMode>() == 220);

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn EnumDisplaySettingsW(device: *const u16, mode: u32, out: *mut DevMode) -> i32;
}

const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;

/// The host display's own current mode: its size, and every refresh rate it
/// runs that size at. `None` when Windows will not say (no desktop, headless
/// service, exotic session) — the 4K fallback then, as before.
fn host_display() -> Option<(u32, u32, Vec<u32>)> {
    // SAFETY: `out` is our own initialized `DevMode`, `device` null reads the
    // session's current display.
    let mut current = DevMode {
        device_name: [0; 32],
        spec_version: 0,
        driver_version: 0,
        size: size_of::<DevMode>() as u16,
        driver_extra: 0,
        fields: 0,
        union_: [0; 4],
        color: 0,
        duplex: 0,
        y_resolution: 0,
        tt_option: 0,
        collate: 0,
        form_name: [0; 32],
        log_pixels: 0,
        bits_per_pel: 0,
        pels_width: 0,
        pels_height: 0,
        display_flags: 0,
        display_frequency: 0,
        rest: [0; 32],
    };
    if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut current) } == 0
        || current.pels_width == 0
        || current.pels_height == 0
    {
        return None;
    }
    let (width, height) = (current.pels_width, current.pels_height);
    let mut rates: Vec<u32> = vec![current.display_frequency.max(1)];
    // The registry's mode list for the same size, so the title sees the high
    // rates the display runs (the 120 Hz ones it looks for): a bounded walk,
    // as the list is finite but its length is only known by reaching its end.
    for index in 0..200 {
        let mut mode = DevMode {
            device_name: [0; 32],
            spec_version: 0,
            driver_version: 0,
            size: size_of::<DevMode>() as u16,
            driver_extra: 0,
            fields: 0,
            union_: [0; 4],
            color: 0,
            duplex: 0,
            y_resolution: 0,
            tt_option: 0,
            collate: 0,
            form_name: [0; 32],
            log_pixels: 0,
            bits_per_pel: 0,
            pels_width: 0,
            pels_height: 0,
            display_flags: 0,
            display_frequency: 0,
            rest: [0; 32],
        };
        // SAFETY: as above, `out` initialized and owned.
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut mode) } == 0 {
            break;
        }
        if mode.pels_width == width
            && mode.pels_height == height
            && mode.display_frequency > 0
            && !rates.contains(&mode.display_frequency)
        {
            rates.push(mode.display_frequency);
        }
    }
    rates.sort_unstable();
    Some((width, height, rates))
}

/// The size of the display the title is told of: the host display's own
/// current size (a console reports the television it is plugged into: a
/// Series X on a 1080p set lists a 1080p mode — the host now gets the same
/// honesty), the 4K of v10.0.2 only when Windows will not say which display
/// this is. Queried once: the monitor the title's window is on is the one it
/// is shown on either way.
fn display_size() -> (u32, u32) {
    static SIZE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| {
        let (size, source) = match host_display() {
            Some((width, height, _)) => ((width, height), "the host display's current mode"),
            None => ((3840, 2160), "the host display is not known; the 4K one"),
        };
        tracing::info!(
            width = size.0,
            height = size.1,
            from = source,
            "display: the mode reported to the title"
        );
        size
    })
}

/// The mode list the title is offered: the host display's own size at every
/// rate it runs it (a 1440p 165 Hz monitor lists 1440p at 60, 144 and 165;
/// the title that looks for a 120 Hz mode finds it), falling back to the one
/// 4K@60 mode of v10.0.2 when the host display is not known.
extern "system" fn modes(
    _: This,
    _format: u32,
    _flags: u32,
    count: *mut u32,
    out: *mut Mode,
) -> HRESULT {
    let list = display_modes();
    // SAFETY: the title passes its count (null is tolerated).
    let Some(count) = (unsafe { count.as_mut() }) else {
        return E_INVALIDARG;
    };
    let needed = list.len() as u32;
    if out.is_null() {
        *count = needed;
        return S_OK;
    }
    if *count < needed {
        *count = needed;
        return MORE_DATA;
    }
    // SAFETY: checked non-null; room for `*count >= needed` modes.
    for (slot, mode) in unsafe { std::slice::from_raw_parts_mut(out, needed) }
        .iter_mut()
        .zip(list)
    {
        *slot = mode;
    }
    *count = needed;
    S_OK
}

/// The modes [`modes`] offers, once per run: the display's size at each rate,
/// as [`host_display`] read them, each `{width, height, rate}` as a console
/// mode (progressive, unscaled).
fn display_modes() -> Vec<Mode> {
    static MODES: std::sync::OnceLock<Vec<Mode>> = std::sync::OnceLock::new();
    MODES
        .get_or_init(|| {
            let list = match host_display() {
                Some((width, height, rates)) => rates
                    .iter()
                    .map(|&rate| Mode {
                        width,
                        height,
                        refresh: [rate, 1],
                        format: 0,
                        scanlines: 1, // progressive
                        scaling: 0,
                        flags: 0,
                    })
                    .collect(),
                None => {
                    let (width, height) = display_size();
                    vec![Mode {
                        width,
                        height,
                        refresh: [60, 1],
                        format: 0,
                        scanlines: 1, // progressive
                        scaling: 0,
                        flags: 0,
                    }]
                }
            };
            tracing::info!(
                modes = list.len(),
                "display: the mode list reported to the title"
            );
            list
        })
        .clone()
}

/// IUnknown 3, object 4, output 15 (12 as on PC, then 3 console ones).
static OUTPUT_FUNCTIONS: Table<32> = {
    let mut f = object::missing_table::<OUTPUT, 32>();
    f[0] = output_query as *const ();
    f[6] = output_parent as *const (); // 0x30
    f[21] = modes as *const (); // 0xa8
    Table(f)
};
