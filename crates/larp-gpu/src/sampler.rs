//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;

enum MipBias {
    Auto,
    AutoSoft,
    Offset(f32),
    Off,
}

fn mip_bias_offset() -> f32 {
    static MODE: OnceLock<MipBias> = OnceLock::new();
    let mode = MODE.get_or_init(|| {
        let value = std::env::var("LARP_MIP_BIAS").unwrap_or_default();
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => MipBias::Auto,
            "auto-soft" => MipBias::AutoSoft,
            "off" => MipBias::Off,
            value => match value.parse::<f32>() {
                Ok(offset) if offset.is_finite() => MipBias::Offset(offset),
                _ => {
                    tracing::warn!(value, "sampler: invalid LARP_MIP_BIAS, using auto");
                    MipBias::Auto
                }
            },
        }
    });
    let Some(ratio) = crate::dlss::render_ratio() else { return 0.0 };
    match mode {
        MipBias::Auto => ratio.log2() - 1.0,
        MipBias::AutoSoft => ratio.log2(),
        MipBias::Offset(offset) => *offset,
        MipBias::Off => 0.0,
    }
}

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self, mip_bias_offset: impl FnOnce() -> f32) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        let mut bias = if self.bias.is_finite() {
            self.bias.clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
        } else {
            0.0
        };
        let min_lod = if self.min_lod.is_finite() { self.min_lod.max(0.0) } else { 0.0 };
        let max_lod = if self.max_lod.is_nan() {
            min_lod
        } else {
            self.max_lod.max(min_lod)
        };
        let sanitize_addr = |mode: u32| {
            let m = if (1..=5).contains(&mode) { mode } else { 3 };
            D3D12_TEXTURE_ADDRESS_MODE(m as i32)
        };
        let sanitize_border = |c: f32| {
            if c.is_finite() { c.clamp(-65504.0, 65504.0) } else { 0.0 }
        };
        if reduction == 0
            && self.compare < LESS
            && self.mip != 0
            && min_lod < max_lod
            && (aniso || linear(self.min) != 0 || linear(self.mag) != 0)
        {
            let offset = mip_bias_offset();
            if offset != 0.0 {
                bias = (bias + offset).clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX);
            }
        }
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: sanitize_addr(self.address[0]),
            AddressV: sanitize_addr(self.address[1]),
            AddressW: sanitize_addr(self.address[2]),
            MipLODBias: bias,
            MaxAnisotropy: if aniso {
                self.anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: [
                sanitize_border(self.border[0]),
                sanitize_border(self.border[1]),
                sanitize_border(self.border[2]),
                sanitize_border(self.border[3]),
            ],
            MinLOD: min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                min_lod
            } else {
                max_lod
            },
        }
    }
}

/// Optional hardware anisotropy ceiling (`LARP_MAX_ANISO=1..=16` or `auto`
/// which caps UMA APUs at 4× to save DDR5/LPDDR5X memory bandwidth).
fn max_anisotropy_cap() -> u32 {
    static CAP: OnceLock<u32> = OnceLock::new();
    *CAP.get_or_init(|| {
        let raw = std::env::var("LARP_MAX_ANISO").unwrap_or_default();
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") {
            let is_uma = crate::host::host().is_some_and(|h| h.is_cache_coherent_uma());
            let cap = if is_uma { 4 } else { 16 };
            tracing::info!(max_anisotropy = cap, is_uma, "sampler: auto LARP_MAX_ANISO");
            return cap;
        }
        if let Ok(n) = trimmed.parse::<u32>() {
            let cap = n.clamp(1, 16);
            tracing::info!(max_anisotropy = cap, "sampler: capped via LARP_MAX_ANISO");
            return cap;
        }
        16
    })
}

fn clamp_anisotropy_with(mut desc: D3D12_SAMPLER_DESC, cap: u32) -> D3D12_SAMPLER_DESC {
    if cap < 16 && desc.MaxAnisotropy > cap {
        desc.MaxAnisotropy = cap.max(1);
    }
    desc
}

pub(crate) fn clamp_anisotropy(desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    clamp_anisotropy_with(desc, max_anisotropy_cap())
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host(mip_bias_offset)
}

#[cfg(test)]
mod tests {
    use super::Fields;

    #[test]
    fn bias_only_changes_mipmapped_texture_filters() {
        let linear = Fields {
            mag: 1,
            min: 1,
            mip: 2,
            mode: 0,
            address: [1; 3],
            anisotropy: 8,
            compare: 1,
            min_lod: 0.0,
            max_lod: 8.0,
            bias: 0.5,
            border: [0.0; 4],
        };
        let offset = || -1.5;
        assert_eq!(linear.host(offset).MipLODBias, -1.0);
        assert_eq!(Fields { min: 3, ..linear }.host(offset).MipLODBias, -1.0);
        for excluded in [
            Fields { compare: 2, ..linear },
            Fields { mode: 1, ..linear },
            Fields { mode: 2, ..linear },
            Fields { mip: 0, ..linear },
            Fields { max_lod: 0.0, ..linear },
            Fields { mag: 0, min: 0, ..linear },
        ] {
            assert_eq!(excluded.host(offset).MipLODBias, linear.bias);
        }

        let aniso_desc = Fields { mag: 3, min: 3, anisotropy: 16, ..linear }.host(|| 0.0);
        assert_eq!(aniso_desc.MaxAnisotropy, 16);
        assert_eq!(super::clamp_anisotropy_with(aniso_desc, 4).MaxAnisotropy, 4);
        assert_eq!(super::clamp_anisotropy_with(aniso_desc, 16).MaxAnisotropy, 16);
    }

    #[test]
    fn sanitizes_invalid_lod_address_and_border_fields() {
        let dirty = Fields {
            mag: 1,
            min: 1,
            mip: 2,
            mode: 0,
            address: [0, 2, 99],
            anisotropy: 0,
            compare: 0,
            min_lod: -4.0,
            max_lod: f32::NAN,
            bias: f32::NAN,
            border: [f32::NAN, f32::INFINITY, -f32::INFINITY, 1.0],
        };
        let d = dirty.host(|| -1.0);
        assert_eq!(d.AddressU.0, 3);
        assert_eq!(d.AddressV.0, 2);
        assert_eq!(d.AddressW.0, 3);
        assert_eq!(d.MinLOD, 0.0);
        assert_eq!(d.MaxLOD, 0.0);
        assert_eq!(d.MipLODBias, 0.0);
        assert_eq!(d.BorderColor, [0.0, 0.0, 0.0, 1.0]);
    }
}
