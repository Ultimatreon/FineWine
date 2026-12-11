# FineWine · Leonida (`Ultimatreon/finewine-leonida`)

**FineWine · Leonida** is a high-performance Windows x64 **Xbox Series compatibility layer** and custom desktop launcher (`FineWine Launcher`) that translates Xbox Series D3D12.X / HLE titles natively onto Windows Direct3D 12.

> **Upstream Lineage:** Forked from [`larp`](https://github.com/larpcity/larp) / [VODKA](https://github.com/skuza-oss/vodka) (GPL-3.0-or-later) with **FineWine · Leonida extended engine, APU/UMA memory management, Ryzen hybrid core scheduling, multi-GPU upscaling/frame-generation, layered shader paths, and FineWine Launcher UI upgrades**.

> **Community Testing Notice:** Every build passes full workspace compilation, unit/integration tests, DXIL shader builds, and Fat-LTO packaging, and is **seeking live Xbox Series compatibility community testers** across 6–8 GB NVIDIA/AMD laptops and unified-memory APUs (e.g. Radeon 860M) to report frame times, VRAM telemetry, and logs. On cache-coherent APUs, set `LARP_UMA_MIRROR=1` if you want to verify mirror-copy bypass behavior.

---

### Extended Features in FineWine · Leonida

- **FineWine Launcher Redesign & Custom Leonida Palettes:** Features a horizontal top-navigation shell, top-right Launch/Shader deck, 2-column quick cockpit controls, and built-in **Leonida Sunset** (default), **Vice Keys**, and **Everglades Dusk** themes plus live 14-token custom color pickers synced via `LARP_OVERLAY_THEME` to the in-game `F9`/`F10` overlay.
- **AMD Native Backend (`LARP_AMD_MODE`) & APU Unified Memory Mode (`LARP_APU_MODE`):** Auto-detects `PCI\VEN_1002` and `D3D12_FEATURE_ARCHITECTURE` UMA adapters (`is_uma` / `CacheCoherentUMA`), skips NVIDIA NVAPI/Streamline/NGX stubs cleanly on non-NVIDIA GPUs, combines `LOCAL` + `NON_LOCAL` budgets, caps 16 GB shared-RAM laptops to a safe `7,680 MiB` (`7.5 GiB`) GPU/streaming ceiling via `GlobalMemoryStatusEx` (`LARP_UMA_BUDGET_MB` overridable), and skips redundant UMA host mirrors (`LARP_UMA_MIRROR=1` restores).
- **Ryzen Hybrid Core Scheduling (`crates/larp-core/src/cpusets.rs`):** Queries `GetSystemCpuSetInformation` (`EfficiencyClass` & CPPC `SchedulingClass`) at startup to steer frame, render-list, and command submission threads to **Zen 5 / P-cores** while offloading DirectStorage background decompression workers (`dstorage.rs`) to **Zen 5c / E-cores** (`LARP_HYBRID_PIN=0` to disable).
- **Universal Upscaling & Frame Generation (`DLSS MFG`, `AMD FSR 3.1/4`, `Intel XeSS 3.0.2`):**
  - Automatic **FSR 4 → FSR 3.1.x** version fallback (`ffxOverrideVersion`, overridable via `LARP_FSR_VERSION`) + optional async compute frame interpolation (`LARP_FSR_FG_ASYNC=1`).
  - Automatic `LARP_MIP_BIAS=auto-soft` (`log2(render/display)`) for FSR/XeSS and `auto` for DLSS when left on Auto, keeping upscaled textures crisp.
  - Supports NVIDIA DLSS 2×–4× MFG (via Streamline + built-in MFG-Unlocker), AMD FSR 2× across all GPUs, and Intel XeSS FG (2× NVIDIA/AMD, 2×–4× Intel Arc + XeLL).
- **Hardware D3D12 Tier-1 VRS (`LARP_HOST_VRS`):** Applies `ID3D12GraphicsCommandList5::RSSetShadingRate` (`adaptive`, `auto`, `1x2`, `2x1`, `2x2`) on 3D depth/multi-RT passes while keeping UI/HUD passes sharp at `1×1`.
- **Layered Shader Paths (`LARP_SHADER_REPLACE`) & DXIL Optimizations:** Supports semicolon-separated shader override folders (`custom_dir;bundled_dir`) configured in **Settings → Game & Paths**, extended `fast_fp` identities (`-1.0` and additive inverse folding with strict `SV_Position` invariance), and opt-in NVIDIA `LARP_HOST_FLOAT=1` (`FMax`/`FMin`/`med3`/legacy-mul).
- **6–8 GB VRAM Maximizer & Low-Latency Pacing:** Raises `auto_category_target` on `>= 5.5 GiB` GPUs from `33%` to `44%` (`* 11 / 25`) with `192–768 MiB` kept-mip retention under the `93.75%` safety ceiling; expands frame caps (`70 / 75 / 90 / 120 / Uncapped`) with high-priority D3D12 queues (`LARP_QUEUE_PRIORITY`), Waitable Swapchain (`LARP_MAX_FRAME_LATENCY`), 32-spin fence waits, and `-PgoGenerate` / `-PgoUse` PGO support in [`scripts/build-release.ps1`](scripts/build-release.ps1).
- **One-Click Xbox Series Profiles:** **Series S · Native 40 FPS** (pure native cost-cutting + `2×2` HW VRS + `4×` Aniso + FSR Performance with zero FG lag for Radeon 860M / 6 GB laptops), **Laptop · FSR / DLSS FG 80**, **High FPS · 100+**, and **Series X · Ultra**.

**This repository and its release archives contain no copyrighted game binaries, assets, saves, caches, or proprietary SDK binaries.** Supply your own copy of a compatible Xbox Series title (`game_scarlett_master.exe`). Hand-written replacement HLSL shaders are documented in [`shaders/replace/README.md`](shaders/replace/README.md).

---

## Requirements

- **OS & CPU:** Windows 10 or 11 x64, x86-64-v3 CPU with AVX2.
- **Direct3D 12 GPU:** Shader Model 6.6, Resource Binding Tier 3, 32-lane wave support, and DXR (NVIDIA RTX 20/30/40/50, AMD RX 6000+/RDNA 2+/Radeon 860M APU, or Intel Arc).
- **Runtimes:** Microsoft D3D12 Agility SDK 1.620.2 plus optional verified **DLSS**, **AMD FidelityFX (FSR)**, **Intel XeSS**, **Streamline**, **MFG-Unlocker**, and **SDL3** runtime packages downloadable inside the launcher's **Runtimes** tab or via [`scripts/get-runtimes.ps1`](scripts/get-runtimes.ps1).

---

## Quick Start

1. Download the release ZIP and `SHA256SUMS.txt` from **GitHub Releases**, verify with `Get-FileHash -Algorithm SHA256`, and extract into a writable folder outside your game directory.
2. Launch **`vodka-launcher.exe`** (**FineWine Launcher**) beside **`vodka.exe`** (core compatibility executable).
3. Point FineWine to your Xbox Series title folder, open **Runtimes** to install the verified DLLs for your GPU (**DLSS + Streamline** for RTX, **FSR** for AMD/Radeon 860M, or **XeSS** for Intel Arc), pick a **Performance Profile** on the **Play** cockpit, and click **Play**.

### Command Line Example

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,FSR,SDL3
$env:LARP_FSR_PATH = Join-Path $PWD.Path 'fsr'
$env:LARP_HOST_VRS = 'auto'
$env:LARP_MAX_ANISO = 'auto'
.\vodka.exe run 'F:\Games\Xbox Series Title\game_scarlett_master.exe' --execute --console series-s
```

Use `.\vodka.exe prepare-shaders 'F:\Games\Xbox Series Title' --pipelines` to pre-warm shader & pipeline caches before launching.

---

## Key Environment Knobs

- `LARP_AMD_MODE=1|0` — Force-skip or enable AMD/non-NVIDIA FidelityFX path (auto-detected by default).
- `LARP_APU_MODE=1|0` — Toggle UMA `7.5 GiB` RAM-safe cap (`LARP_UMA_BUDGET_MB`) and zero-copy mirror optimizations.
- `LARP_HYBRID_PIN=0` — Disable Zen 5/5c / P+E hybrid `SetThreadSelectedCpuSets` scheduling.
- `LARP_HOST_VRS=off|adaptive|auto|1x2|2x1|2x2` — Hardware D3D12 Tier-1 VRS on 3D passes (`1×1` preserved on HUD).
- `LARP_MAX_ANISO=auto|4|8|16` — Anisotropic filtering clamp (`auto` sets `4×` on `CacheCoherentUMA`).
- `LARP_MIP_BIAS=auto|auto-soft|<float>` — Texture LOD bias (`auto-soft` matches FSR/XeSS `log2` ratio).
- `LARP_SHADER_REPLACE=<dir1>;<dir2>` — Layered `.dxil` shader override folders (earlier paths take priority).
- `LARP_FSR_VERSION=3.1|4` & `LARP_FSR_FG_ASYNC=1` — Provider selection override and async compute FSR interpolation.
- `LARP_HOST_FLOAT=1` — NVIDIA `FMax`/`FMin`, `med3` clamp, and legacy multiply shader lowering.
- `LARP_QUEUE_PRIORITY=high|realtime|normal` & `LARP_MAX_FRAME_LATENCY=1|2|3|off` — GPU scheduler priority & waitable swapchain depth.

---

## Build From Source

Requires Rust toolchain (`1.88+`, tested with `1.98.1`), Visual Studio Build Tools (C++ x64), Windows SDK (`dxc.exe`), Node.js, and `pnpm`.

```powershell
.\scripts\build-release.ps1 -TargetDir D:\finewine-target
```

Pass `-PgoGenerate` or `-PgoUse <merged.profdata>` for PGO builds. Package outputs land in `dist\`.

---

## License & Upstream Credits

**FineWine · Leonida** is licensed under **GPL-3.0-or-later** ([`LICENSE`](LICENSE)). Upstream projects, authors, and original notices remain intact per GPLv3 section 6:

- **[`larp`](https://github.com/larpcity/larp)** (`larpcity/larp` & `CNF` build) and **[VODKA](https://github.com/skuza-oss/vodka)** (by **skuza**, Fluxer community, mirror [`git.gtahub.st/skuza/vodka`](https://git.gtahub.st/skuza/vodka)) — direct upstream Xbox Series compatibility layer & launcher foundation.
- **[VIctory](https://github.com/Marvisak/VIctory)** (Marvisak & contributors) — original Xbox Series compatibility layer.
- **[XCL](https://github.com/ivall/xcl)** (ivall & contributors) — title behavior reference fixes.
- **[Darner](https://git.gtahub.st/TrustNo1/Darner)** (TrustNo1 & contributors) — KBM bindings, 1:1 mouse aim, menu/map hooks, and post-processing shader/hook strips (with VIda & ZiZc3's VI-Patch).
- **[Community Enhanced larp](https://github.com/gamingwithhomie/larp)** — save recovery, BC7 decoding, sync/readback & stability fixes.
- **[VI-Ultrawide](https://github.com/outcome/VI-Ultrawide)** (outcome) — built-in ultrawide & 16:10 resolution support (`crates/larp-ultrawide`).
- **[OceanDrive](https://oceanport.site/SpaYco/OceanDrive)** (SpaYco), **GIMZZY** (`v3.0.0` audio/memory/DXR optimizations), **DropItLikeItsHot**, **MiniXS**, **Boxon**, and **[Universal MFG-Unlocker](https://github.com/dashdogy/MFG-Unlocker)** (`dashdogy`).
