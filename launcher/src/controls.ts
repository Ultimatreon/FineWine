import type { Definition, LaunchOptions, Paths, SettingsTab } from './types'

export interface PathFieldMeta {
  key: keyof Paths
  label: string
  shortLabel: string
  optional?: boolean
  advanced?: boolean
  ext?: string
  help: string
}

export const pathFields: PathFieldMeta[] = [
  {
    key: 'gameDir',
    label: 'Game Folder',
    shortLabel: 'Game',
    help: 'Folder containing game_scarlett_master.exe',
  },
  {
    key: 'larpExe',
    label: 'FineWine Core (finewine.exe)',
    shortLabel: 'finewine.exe',
    ext: 'exe',
    help: 'Path to finewine.exe',
  },
  {
    key: 'dataDir',
    label: 'Data Directory',
    shortLabel: 'Data',
    help: 'Saves and settings.ini',
  },
  {
    key: 'cacheDir',
    label: 'Shader Cache Directory',
    shortLabel: 'Cache',
    help: 'Compiled shaders and pipeline cache',
  },
  {
    key: 'bindings',
    label: 'Mouse & Keyboard Bindings',
    shortLabel: 'Bindings',
    optional: true,
    ext: 'ini',
    help: 'Optional custom bindings.ini file',
  },
  {
    key: 'shaderReplace',
    label: 'Shader Override Folder(s)',
    shortLabel: 'Shaders',
    optional: true,
    advanced: false,
    help: 'Optional custom .dxil shader folder(s) — layers over bundled shader-replace/ (separate multiple paths with ;)',
  },
]

export type LaunchControlType = 'segmented' | 'select' | 'toggle' | 'integer' | 'decimal' | 'dll'

export interface LaunchFieldMeta {
  key: keyof LaunchOptions
  label: string
  description: string
  control: LaunchControlType
  choices?: [string, string][]
  placeholder?: string
  unit?: string
  min?: number
  max?: number
}

const pairChoices = (...values: string[]): [string, string][] => values.map(v => [v, v])

export const launchFields: LaunchFieldMeta[] = [
  {
    key: 'console',
    label: 'Console Profile',
    description: 'Series S uses less VRAM and hits 60 FPS more easily; Series X uses higher console presets.',
    control: 'segmented',
    choices: [
      ['series-s', 'Series S'],
      ['series-x', 'Series X'],
    ],
  },
  {
    key: 'useMfgUnlocker',
    label: 'Built-in MFG-Unlocker',
    description: 'Automatically unlocks native Streamline DLSS Frame Generation (2×–4×) on GeForce RTX 20/30/40 GPUs.',
    control: 'toggle',
  },
  {
    key: 'perfOverlay',
    label: 'Performance Overlay',
    description: 'Shows frame time, FPS, and VRAM usage on screen (toggle anytime with F9).',
    control: 'toggle',
  },
  {
    key: 'hidePipelineBanner',
    label: 'Hide Compiling Pipelines Banner',
    description: 'Hides the top-of-screen "Compiling pipelines" progress bar while keeping background pipeline compilation active.',
    control: 'toggle',
  },
  {
    key: 'dsTriggers',
    label: 'DualSense Adaptive Triggers',
    description: 'Sends the game\'s own PS5 trigger effects to L2/R2 (gun resistance, the throttle notch in cars), with the PS5 rumble curve and the light bar. USB and Bluetooth; turns on by itself when a DualSense is connected.',
    control: 'toggle',
  },
  {
    key: 'dsTriggerStrength',
    label: 'Trigger Strength',
    description: 'How stiff the adaptive triggers feel.',
    control: 'select',
    choices: [
      ['strong', 'Strong (PS5)'],
      ['medium', 'Medium'],
      ['weak', 'Weak'],
      ['off', 'Off'],
    ],
  },
  {
    key: 'dsLightbar',
    label: 'Light Bar',
    description: 'Dynamic follows the game (police lights flash red and blue, as on PS5).',
    control: 'select',
    choices: [
      ['dynamic', 'Dynamic (game)'],
      ['off', 'Off'],
      ['blue', 'Blue'],
      ['red', 'Red'],
      ['amber', 'Amber'],
      ['magenta', 'Magenta'],
      ['white', 'White'],
    ],
  },
  {
    key: 'dsHaptics',
    label: 'DualSense Haptics (USB)',
    description: 'Plays the game\'s PS5 haptic effects on the controller\'s actuators. USB cable only; the controller speaker stays silent.',
    control: 'toggle',
  },
  {
    key: 'ultrawide',
    label: 'Ultrawide',
    description: 'Loads the bundled VI-Ultrawide mod by outcome: renders at your monitor\'s own resolution (21:9, 32:9) with the HUD and menus fitted to it. Options in ultrawide\\uw-options.ini.',
    control: 'toggle',
  },
  {
    key: 'allowTearing',
    label: 'Allow Tearing (VRR / Low Latency)',
    description: 'Uses DXGI tearing presents for lowest latency and G-SYNC/FreeSync. Turn Off if you see a horizontal tear line on non-VRR or hybrid laptop displays.',
    control: 'toggle',
  },
  {
    key: 'vsync',
    label: 'VSync',
    description: 'Locks presents to your display refresh (sync interval 1) to eliminate screen tearing, including with DLSS Frame Generation when supported by your driver.',
    control: 'toggle',
  },
  {
    key: 'gameLanguage',
    label: 'Game Language',
    description: 'Overrides the in-game text and subtitle language (LARP_GAME_LANGUAGE). Leave on System Default to match Windows.',
    control: 'select',
    choices: [
      ['auto', 'System Default'],
      ['en-US', 'English'],
      ['fr-FR', 'Français'],
      ['de-DE', 'Deutsch'],
      ['it-IT', 'Italiano'],
      ['es-ES', 'Español (España)'],
      ['es-MX', 'Español (Latinoamérica)'],
      ['pt-BR', 'Português (Brasil)'],
      ['pt-PT', 'Português (Portugal)'],
      ['ru-RU', 'Русский'],
      ['pl-PL', 'Polski'],
      ['ko-KR', '한국어'],
      ['zh-CN', '简体中文'],
      ['zh-TW', '繁體中文'],
    ],
  },
  {
    key: 'autoMinimize',
    label: 'Minimize Launcher While Playing',
    description: 'Minimizes the launcher window when the game starts and restores it on exit. Also prevents the launcher window from interfering with NVIDIA Instant Replay.',
    control: 'toggle',
  },
  {
    key: 'skipIntro',
    label: 'Skip Intro Movies',
    description: 'Jumps straight past startup logos to the title screen.',
    control: 'toggle',
  },
  {
    key: 'weatherFix',
    label: 'Dynamic Weather Fix (Experimental)',
    description: 'Fixes stuck weather locks, seasonal schedule progression, and day-0 forecast wraparound (ported from sov87/larp-weather-fix). Off by default.',
    control: 'toggle',
  },
  {
    key: 'asyncCompute',
    label: 'Async Compute Queue',
    description: 'Runs compute workloads on a dedicated D3D12 compute queue for higher 1% lows. Turn Off if you experience GPU device-removed crashes on older drivers.',
    control: 'toggle',
  },
  {
    key: 'hostVrs',
    label: 'Hardware VRS (D3D12 Tier 1)',
    description: 'Applies hardware Variable Rate Shading to 3D passes while keeping UI/HUD crisp at 1×1. Adaptive scales dynamically between 1×1, 1×2, and 2×2 from live frame time.',
    control: 'select',
    choices: [
      ['off', 'Off'],
      ['adaptive', 'Adaptive · Dynamic Frame-Time Scaling'],
      ['auto', 'Auto (APU 2×2 / dGPU 1×2)'],
      ['1x2', '1×2 (Subtle · Best Quality)'],
      ['2x1', '2×1 (Subtle Horizontal)'],
      ['2x2', '2×2 (Max Raw FPS Boost)'],
    ],
  },
  {
    key: 'maxAniso',
    label: 'Anisotropic Filtering Cap',
    description: 'Clamps sampler anisotropy (16× down to 4×) to save memory bandwidth on APUs and 6 GB laptops. Auto caps UMA APUs at 4×.',
    control: 'select',
    choices: [
      ['default', 'Default (16×)'],
      ['auto', 'Auto (4× on APU / 16× dGPU)'],
      ['4', '4× (Bandwidth Saver)'],
      ['8', '8× (Balanced)'],
      ['16', '16× (Maximum)'],
    ],
  },
  {
    key: 'hostFloat',
    label: 'NVIDIA Fast Float Lowering',
    description: 'Enables native FMax/FMin, med3 clamp, and legacy mul fast-float shader paths (LARP_HOST_FLOAT=1) on NVIDIA RTX GPUs for lower ALU/register pressure.',
    control: 'toggle',
  },
  {
    key: 'queuePriority',
    label: 'D3D12 GPU Queue Priority',
    description: 'Sets graphics and async compute command queue scheduling priority relative to Windows background apps (LARP_QUEUE_PRIORITY).',
    control: 'select',
    choices: [
      ['high', 'High (Recommended)'],
      ['realtime', 'Realtime (Max GPU Priority)'],
      ['normal', 'Normal (Standard Windows)'],
    ],
  },
  {
    key: 'maxFrameLatency',
    label: 'DXGI Max Queued Frames',
    description: 'Waitable swapchain frame queue depth when Streamline/XeSS FG is off (LARP_MAX_FRAME_LATENCY). Lower cuts input lag; higher smooths pacing.',
    control: 'select',
    choices: [
      ['auto', 'Auto (2 Frames)'],
      ['1', '1 Frame (Lowest Input Lag)'],
      ['2', '2 Frames (Balanced)'],
      ['3', '3 Frames (Max Smoothing)'],
      ['off', 'Off (Standard Swapchain)'],
    ],
  },
  {
    key: 'fsrFgAsync',
    label: 'FSR Frame Gen Async Compute',
    description: 'Runs AMD FidelityFX 3.1/4 optical-flow & frame interpolation asynchronously (LARP_FSR_FG_ASYNC=1) to overlap with rendering on RDNA/Arc/RTX GPUs.',
    control: 'toggle',
  },
  {
    key: 'drs',
    label: 'Dynamic Resolution Scaler (DRS)',
    description: 'Closed-loop frame-time governor (LARP_DRS) that steps render scale cleanly down/up across discrete tiers to hold your target FPS without thrashing.',
    control: 'select',
    choices: [
      ['off', 'Off (Fixed Scale)'],
      ['auto', 'Auto (Follows FPS Cap)'],
      ['30', '30 FPS Target'],
      ['40', '40 FPS Target (Series S / 120Hz)'],
      ['60', '60 FPS Target'],
      ['90', '90 FPS Target'],
      ['120', '120 FPS Target'],
    ],
  },
  {
    key: 'drsFloor',
    label: 'DRS Minimum Render Scale',
    description: 'Lowest internal render ratio Dynamic Resolution Scaling is allowed to drop to during heavy GPU bursts (LARP_DRS_FLOOR).',
    control: 'select',
    choices: [
      ['0.667', 'Quality Floor (67%)'],
      ['0.58', 'Balanced Floor (58%)'],
      ['0.50', 'Performance Floor (50%)'],
      ['apu', 'APU Extreme Floor (42%)'],
    ],
  },
  {
    key: 'amdMode',
    label: 'AMD Native Backend (FSR 3.1/4 + DX12)',
    description: 'Auto detects PCI\\VEN_1002 and non-NVIDIA GPUs to skip NVIDIA NVAPI/Streamline/NGX stubs and route directly through AMD FidelityFX (LARP_AMD_MODE).',
    control: 'segmented',
    choices: [
      ['auto', 'Auto (VEN_1002)'],
      ['on', 'Force On'],
      ['off', 'Off'],
    ],
  },
  {
    key: 'apuMode',
    label: 'APU / Unified Memory Mode (UMA)',
    description: 'Auto detects integrated UMA graphics (e.g. Radeon 860M) to cap shared VRAM pools at 7.5 GiB (16 GB RAM safe), skip duplicate RAM mirror copies, and schedule Zen 5/5c CPU cores.',
    control: 'segmented',
    choices: [
      ['auto', 'Auto (UMA)'],
      ['on', 'Force On'],
      ['off', 'Off'],
    ],
  },
  {
    key: 'lazyPipelines',
    label: 'Fast Boot — Lazy Compile',
    description: 'Skip the full warm pass and start the game now: only the pipelines actually drawn are compiled, on every worker at normal priority (memory-guarded). First run builds while you play; later runs read the disk cache. For zero first-run hitches, run Warm Full Pipeline or import a .fwpk pack instead.',
    control: 'toggle',
  },
  {
    key: 'subrenderWorkers',
    label: 'Subrender Workers',
    description: 'Command recording threads (valid range: 5–8; runtime clamps outside this range).',
    control: 'select',
    choices: pairChoices('5', '6', '7', '8'),
  },
  {
    key: 'dlssPreset',
    label: 'DLSS Render Preset',
    description: 'Transformer / CNN render preset for DLSS. Layer defaults to Preset K.',
    control: 'select',
    choices: [['default', 'Default (K)'], ...pairChoices('M', 'L', 'K', 'J', 'E', 'D', 'C', 'B', 'A')],
  },
  {
    key: 'dlssInt8',
    label: 'DLSS INT8 Acceleration (RTX 20/30)',
    description: 'Hardware INT8 Tensor Core kernels for DLSS SR & Ray Reconstruction on RTX 20/30 GPUs (dlssg_sm86). Auto accelerates RR (all modes) & SR Performance/Ultra Perf; Preset M/L forces INT8 on all quality modes including Quality. With the MFG Unlocker on, the INT8 package does DLSS frame generation itself and the Unlocker is not loaded (the two crash together).',
    control: 'select',
    choices: [
      ['off', 'Off (Stock FP16)'],
      ['auto-precision', 'Auto · Precision (INT8)'],
      ['auto-performance', 'Auto · Performance (INT8 2:4)'],
      ['m-int8', 'Preset M · Precision (INT8)'],
      ['m-perf', 'Preset M · Performance (INT8 2:4)'],
      ['l-int8', 'Preset L · Precision (INT8)'],
      ['l-perf', 'Preset L · Performance (INT8 2:4)'],
    ],
  },
  {
    key: 'mipBias',
    label: 'Texture Mip Bias',
    description: 'Auto applies log2(render/display) sharpness for FSR/XeSS or DLSS. Negative sharpens (-0.5); positive (+0.5 to +1.0) lowers mip resolution to cut APU RAM bandwidth.',
    control: 'decimal',
    placeholder: 'Auto',
  },
  {
    key: 'streamBudget',
    label: 'Stream Budget',
    description: 'Caps texture and geometry streaming memory requested by the title.',
    control: 'integer',
    min: 1,
    placeholder: 'Default',
    unit: 'MB',
  },
  {
    key: 'cardBudget',
    label: 'Card VRAM Budget',
    description: 'Caps the VRAM allocation budget used by the compatibility layer.',
    control: 'integer',
    min: 1,
    placeholder: 'Default',
    unit: 'MB',
  },
  {
    key: 'keptMipsMb',
    label: 'Texture Retention Cache Budget',
    description: 'Optional MiB cap (LARP_KEPT_MIPS_MB) for keeping streamed texture mips resident in VRAM. Leave blank for Auto (192–768 MiB); 16–32 GB GPUs can raise this (e.g. 1024–2048) to reduce re-uploads.',
    control: 'integer',
    min: 1,
    placeholder: 'Auto',
    unit: 'MiB',
  },
  {
    key: 'dstorageCacheGb',
    label: 'DirectStorage Cache Cap',
    description: 'Maximum decoded data kept in the DirectStorage disk cache.',
    control: 'integer',
    min: 0,
    placeholder: '256',
    unit: 'GB',
  },
  {
    key: 'mfgUnlocker',
    label: 'Custom MFG-Unlocker DLL',
    description: 'Optional override DLL path. Leave blank to use the built-in verified mfg/MFGUnlocker.dll.',
    control: 'dll',
  },
  {
    key: 'ultimateEdition',
    label: 'Ultimate Edition',
    description: 'Owned add-on entitlement · 9PN4LLBR8RCH',
    control: 'toggle',
  },
  {
    key: 'viceCityPack',
    label: 'Vice City Pack',
    description: 'Owned add-on entitlement · 9PLVSSH8849X',
    control: 'toggle',
  },
]

export const settingsTabs: { id: SettingsTab; label: string }[] = [
  { id: 'graphics', label: 'Graphics' },
  { id: 'upscaling', label: 'Upscaling & Frame Gen' },
  { id: 'keybinds', label: 'Keybinds' },
  { id: 'game', label: 'Game & Paths' },
  { id: 'advanced', label: 'Advanced' },
]

export interface KeybindActionMeta {
  key: string
  label: string
  pad: string
  description: string
}

export interface KeybindGroupMeta {
  title: string
  collapsible?: boolean
  actions: KeybindActionMeta[]
}

export const sprintModeOptions: SegmentedOption[] = [
  { value: 'tap', label: 'Tap A' },
  { value: 'holda', label: 'Hold A' },
  { value: 'click', label: 'Click LS' },
  { value: 'hold', label: 'Hold LS' },
]

export const promptStyleOptions: SegmentedOption[] = [
  { value: 'auto', label: 'Auto (PC)' },
  { value: 'keys', label: 'PC Keys' },
  { value: 'xbox', label: 'Xbox' },
  { value: 'playstation', label: 'PlayStation' },
]

export const autoCenterOptions: SegmentedOption[] = [
  { value: 'auto', label: 'Auto (1.5s)' },
  { value: 'off', label: 'Off' },
  { value: 'on', label: 'Stock' },
]

export const keybindGroups: KeybindGroupMeta[] = [
  {
    title: 'Native PC Actions',
    actions: [
      { key: 'Headlights', label: 'Headlights', pad: 'Native', description: 'Toggles vehicle headlights without ducking (H by default).' },
      { key: 'QuickThrow', label: 'Quick Throw / Detonate', pad: 'Native', description: 'Throws equipped throwable while aiming and detonates explosives (G by default).' },
      { key: 'SwitchShoulder', label: 'Swap Camera Shoulder', pad: 'Native', description: 'Swaps left/right aiming shoulder without jumping (X by default).' },
      { key: 'Dive', label: 'Dive Underwater', pad: 'Native', description: 'Dives underwater while swimming (Ctrl by default).' },
      { key: 'VehicleAim', label: 'Drive-By Aim', pad: 'Native', description: 'Aims from cars and boats without braking or opening the Weapon Wheel (RMB by default).' },
      { key: 'Focus', label: 'Focus / Special Ability', pad: 'LS+RS', description: 'Single-button Focus / Special trigger (CapsLock or Mouse4 by default).' },
    ],
  },
  {
    title: 'Vehicles & Aircraft',
    actions: [
      { key: 'Handbrake', label: 'Handbrake', pad: 'Car A', description: 'Car handbrake while driving; Space stays Jump on foot and boats.' },
      { key: 'AircraftYawLeft', label: 'Aircraft Yaw Left', pad: 'Air X', description: 'Rudder yaw left while flying planes, helicopters, or blimps (Q by default).' },
      { key: 'AircraftYawRight', label: 'Aircraft Yaw Right', pad: 'Air B', description: 'Rudder yaw right while flying planes, helicopters, or blimps (E by default).' },
    ],
  },
  {
    title: 'Movement & Sprint',
    actions: [
      { key: 'MoveUp', label: 'Move Forward / Accelerate', pad: 'LS Up', description: 'Walk, run, or accelerate vehicles forward.' },
      { key: 'MoveDown', label: 'Move Backward / Brake', pad: 'LS Down', description: 'Walk backward or brake/reverse vehicles.' },
      { key: 'MoveLeft', label: 'Move Left / Steer Left', pad: 'LS Left', description: 'Strafe or steer left.' },
      { key: 'MoveRight', label: 'Move Right / Steer Right', pad: 'LS Right', description: 'Strafe or steer right.' },
      { key: 'Sprint', label: 'Auto-Sprint Key (Optional)', pad: 'Sprint', description: 'Optional extra auto-sprint key (Shift already sprints via A on Classic scheme).' },
    ],
  },
  {
    title: 'Combat & Actions',
    actions: [
      { key: 'RT', label: 'Fire / Attack', pad: 'RT', description: 'Primary trigger (shoot on foot, fire in vehicles).' },
      { key: 'LT', label: 'Aim / Brake', pad: 'LT', description: 'Left trigger (aim on foot, cinematic speed down).' },
      { key: 'A', label: 'Run / Sprint / Confirm', pad: 'A', description: 'Hold Shift to run/sprint on Classic scheme; Enter confirms menus.' },
      { key: 'B', label: 'Reload / Cancel / Melee', pad: 'B', description: 'Reload weapon, melee, or go back in menus.' },
      { key: 'X', label: 'Jump / Climb / Boat Jump', pad: 'X', description: 'Jump, climb, boat jump, or Cinematic Auto Drive.' },
      { key: 'Y', label: 'Enter / Exit Vehicle', pad: 'Y', description: 'Enter, hijack, or exit vehicles.' },
      { key: 'LB', label: 'Weapon Wheel', pad: 'LB', description: 'Hold Tab for Weapon Wheel (mouse selects; scroll cycles items).' },
      { key: 'RB', label: 'Cover / Car Fire', pad: 'RB', description: 'Take cover on foot or fire from vehicles.' },
      { key: 'LS', label: 'Crouch / Horn / Gear', pad: 'LS', description: 'Crouch on foot, horn in cars, landing gear in aircraft.' },
      { key: 'RS', label: 'Look Behind', pad: 'RS', description: 'Look behind on foot and in vehicles (C or Middle Click).' },
    ],
  },
  {
    title: 'Menus & D-Pad',
    actions: [
      { key: 'Menu', label: 'Pause Menu', pad: 'Menu', description: 'Opens the game pause menu and map.' },
      { key: 'View', label: 'Change Camera', pad: 'View', description: 'Cycles camera distance and first-person view.' },
      { key: 'DpadUp', label: 'D-Pad Up / Phone', pad: 'D-Up', description: 'Opens phone / navigates up.' },
      { key: 'DpadDown', label: 'D-Pad Down', pad: 'D-Down', description: 'Character wheel / radar zoom.' },
      { key: 'DpadLeft', label: 'D-Pad Left', pad: 'D-Left', description: 'Left contextual action / radio.' },
      { key: 'DpadRight', label: 'Interact / D-Pad Right', pad: 'D-Right', description: 'Context interact, partner menu, and headlights fallback (E or Right).' },
    ],
  },
  {
    title: 'Minigame Right-Stick Controls',
    collapsible: true,
    actions: [
      { key: 'RightStickMouse', label: 'Hold for Mouse Right-Stick', pad: '360° RS', description: 'Hold Alt to steer the 360° Right Stick with mouse during hotwiring, lockpicking, or fishing (auto-activates in detected minigames).' },
      { key: 'LookUp', label: 'Right Stick Up', pad: 'RS Up', description: 'Keyboard Right Stick up fallback (I by default).' },
      { key: 'LookDown', label: 'Right Stick Down', pad: 'RS Down', description: 'Keyboard Right Stick down fallback (K by default).' },
      { key: 'LookLeft', label: 'Right Stick Left', pad: 'RS Left', description: 'Keyboard Right Stick left fallback (J by default).' },
      { key: 'LookRight', label: 'Right Stick Right', pad: 'RS Right', description: 'Keyboard Right Stick right fallback (L by default).' },
    ],
  },
]

/** Player-facing primary Graphics tab fields (in clean player priority order). */
export const graphicsTabFields: string[] = [
  'console',
  'display_mode',
  'hdr',
  'resolution',
  'ultrawide',
  'allowTearing',
  'vsync',
  'frame_rate',
  'texture_detail',
  'gamma',
  'perfOverlay',
  'hidePipelineBanner',
]

/** DualSense options shown on the Controls page. */
export const dualsenseFields: string[] = ['dsTriggers', 'dsTriggerStrength', 'dsLightbar', 'dsHaptics']

/** Post-processing & screen effect toggles shown under Graphics. */
export const postfxFields: string[] = [
  'motion_blur',
  'depth_of_field',
  'vignette',
  'aim_vignette',
  'dark_edges',
  'heat_haze',
]

/** World detail & population: lower to cut CPU load in the city (applied live). */
export const worldFields: string[] = ['draw_scale', 'crowd_density', 'traffic_density']

/** High-impact GPU & ray-tracing tuning fields surfaced directly on Graphics. */
export const perfTuningFields: string[] = [
  'amdMode',
  'apuMode',
  'hostVrs',
  'maxAniso',
  'hostFloat',
  'vrs_enabled',
  'bvh_quality',
  'rt_directional_shadows',
  'rt_local_shadows',
  'volumetrics_quality',
  'reflection_quality',
  'global_illumination_quality',
]

/** Dedicated Upscaling & Frame Gen tab fields. */
export const upscalingTabFields: string[] = [
  'upscaler',
  'upscaler_mode',
  'drs',
  'drsFloor',
  'dlssPreset',
  'ray_reconstruction',
  'dlssInt8',
  'upscaler_sharpening',
  'upscaler_sharpener',
  'frame_generation',
  'frame_generator',
  'fsrFgAsync',
  'useMfgUnlocker',
  'reflex',
]

/** Game & everyday paths tab (launch preference + core user directories). */
export const gameTabLaunchFields: string[] = ['gameLanguage', 'autoMinimize', 'skipIntro', 'weatherFix']
export const gameTabPathKeys: (keyof Paths)[] = ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings', 'shaderReplace']

/** Advanced tuning fields moved cleanly out of everyday tabs. */
export const advancedEngineFields: string[] = [
  'asyncCompute',
  'queuePriority',
  'maxFrameLatency',
  'lazyPipelines',
  'subrenderWorkers',
  'mipBias',
  'streamBudget',
  'cardBudget',
  'keptMipsMb',
  'dstorageCacheGb',
  'scaling_mode',
  'taa',
  'motion_blur_limit',
  'motion_blur_scale',
  'sync_interval',
]

export const advancedOverrideFields: string[] = ['mfgUnlocker', 'ultimateEdition', 'viceCityPack']

/** Friendly player-facing description overrides for common settings.ini fields. */
export const friendlyDescriptions: Record<string, string> = {
  display_mode: 'Borderless fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed uses a standard movable frame. Alt+Enter toggles anytime.',
  hdr: 'HDR10 output (BT.2020 PQ). Requires Windows HDR enabled on an HDR display; falls back cleanly to SDR otherwise (applies on next launch).',
  resolution: 'Output display resolution. 16:10 sizes (2560×1600, 1920×1200, ...) turn on the bundled any-resolution patches (VI-Ultrawide) automatically; uw-options.ini is not used with them.',
  frame_rate: 'Target frame-rate cap (20–240 or Uncapped). Pick 70–240 or Uncapped to run past the 60 FPS console limit.',
  upscaler: 'Render at a lower internal resolution and reconstruct cleanly with DLSS, FSR, or XeSS.',
  upscaler_mode: 'Higher quality renders more native pixels; Performance gives more FPS. Native / DLAA renders at full resolution for the best image (Series X only, needs the most VRAM).',
  ray_reconstruction: 'Replaces built-in spatial RT denoisers with NVIDIA DLSS Ray Reconstruction (Preset F). Requires nvngx_dlssd.dll in Runtimes.',
  upscaler_sharpening: 'Post-upscale sharpening strength (HDR-safe AMD RCAS/CAS for DLSS, built-in RCAS for FSR).',
  upscaler_sharpener: 'DLSS sharpening filter: RCAS prevents halos and damps RT grain (default); CAS adds extra micro-contrast pop.',
  frame_generation: 'Inserts generated frames between rendered frames for smoother motion (FSR is 2×; XeSS is 2× on NVIDIA/AMD and up to 4× on Intel Arc).',
  frame_generator: 'DLSS uses NVIDIA Streamline (2×–4×); FSR works on any GPU (2×); XeSS runs at 2× on NVIDIA/AMD and 2×–4× on Intel Arc.',
  reflex: 'Reduces input latency, especially helpful with DLSS Frame Generation.',
  texture_detail: 'Lowering texture detail saves VRAM on 8 GB GPUs.',
  motion_blur: 'Camera and object motion blur.',
  depth_of_field: 'Experimental. Off keeps distant scenes and backgrounds sharp (applies on next launch).',
  vignette: 'Experimental. Off removes corner darkening; uses translated composite shader on next launch.',
  aim_vignette: 'Experimental (build 1.0.2.1). Off removes extra dark vignette when aiming or driving fast.',
  dark_edges: 'Experimental (partial). Off removes dark top/bottom/side screen gradients; re-enable if blocky artifacts appear.',
  heat_haze: 'Experimental. Off skips heat shimmer distortion in early composite & scattering while keeping sky/atmosphere intact.',
  draw_scale: 'How far objects and grass are drawn. Below 100% cuts CPU draw calls in the city; changes apply live.',
  crowd_density: 'How many pedestrians spawn. Lower cuts CPU AI and draw load; changes apply live.',
  traffic_density: 'How many road and parked vehicles spawn. Lower cuts CPU simulation and draw load; changes apply live.',
  gamma: 'Display brightness curve. Auto matches the console default (2.40).',
}

export interface SegmentedOption {
  value: string
  label: string
  matches?: string[]
  disabled?: boolean
  title?: string
}

export const segmentedTitleControls: Record<string, SegmentedOption[]> = {
  display_mode: [
    { value: 'default', label: 'Borderless', matches: ['default', 'borderless'] },
    { value: 'windowed', label: 'Windowed' },
  ],
  hdr: [
    { value: 'default', label: 'Off', matches: ['default', 'off'] },
    { value: 'on', label: 'On' },
  ],
  upscaler: [
    { value: 'default', label: 'Auto' },
    { value: 'off', label: 'Off' },
    { value: 'dlss', label: 'DLSS' },
    { value: 'fsr', label: 'FSR' },
    { value: 'xess', label: 'XeSS' },
  ],
  ray_reconstruction: [
    { value: 'off', label: 'Off', matches: ['default', 'off'] },
    { value: 'on', label: 'On' },
  ],
  upscaler_sharpener: [
    { value: 'default', label: 'RCAS', matches: ['default', 'rcas'] },
    { value: 'cas', label: 'CAS' },
  ],
  frame_generation: [
    { value: 'default', label: 'Off', matches: ['default', 'off'] },
    { value: '2x', label: '2×' },
    { value: '3x', label: '3×' },
    { value: '4x', label: '4×' },
  ],
  frame_generator: [
    { value: 'default', label: 'Auto' },
    { value: 'dlss', label: 'DLSS' },
    { value: 'fsr', label: 'FSR' },
    { value: 'xess', label: 'XeSS' },
  ],
  reflex: [
    { value: 'default', label: 'Auto' },
    { value: 'off', label: 'Off' },
    { value: 'on', label: 'On' },
    { value: 'boost', label: 'Boost' },
  ],
  texture_detail: [
    { value: 'default', label: 'Full', matches: ['default', 'full'] },
    { value: '1 level down', label: '−1 Level' },
    { value: '2 levels down', label: '−2 Levels' },
  ],
  taa: [
    { value: 'default', label: 'Auto' },
    { value: '0', label: 'Off (0)' },
    { value: '1', label: '1' },
    { value: '2', label: '2' },
  ],
  motion_blur: [
    { value: 'default', label: 'Auto' },
    { value: 'off', label: 'Off' },
    { value: 'on', label: 'On' },
  ],
}

export function isBinarySwitchDef(def: Definition): boolean {
  return def.choices.length === 2 && def.choices[0] === 'off' && def.choices[1] === 'on'
}

export function advancedGroup({ key }: Definition): string {
  if (key.includes('shadow') || key.startsWith('rt_') || key === 'bvh_quality') return 'Shadows & Ray Tracing'
  if (
    /(lighting|illumination|transmission|subsurface|volumetrics|lens_flares|timecycle)/.test(key) &&
    !key.startsWith('water_')
  ) {
    return 'Lighting & Global Illumination'
  }
  if (/(water|mirror|reflection|ssro)/.test(key)) return 'Water & Reflections'
  if (key.startsWith('vehicle_') || key.startsWith('ped_')) return 'World, Vehicles & Peds'
  if (/(lod|texture|tex_|mip|cull|imposter)/.test(key) && !key.startsWith('weapon_')) return 'LOD & Streaming'
  return 'World, Vehicles & Peds'
}

export const advancedGroups = [
  'Shadows & Ray Tracing',
  'Lighting & Global Illumination',
  'Water & Reflections',
  'LOD & Streaming',
  'World, Vehicles & Peds',
]

export const runtimeHighlights: Record<string, string> = {
  agility: 'Core D3D12',
  sdl: 'Window & Input',
  dlss: 'RTX Upscaling',
  'dlss-rr': 'RTX Ray Reconstruction',
  'dlss-int8': 'RTX 20/30 INT8 Acceleration',
  fsr: 'Universal FSR',
  xess: 'Intel XeSS SR + FG',
  streamline: 'DLSS Frame Gen + Reflex',
  mfg: 'RTX 20/30/40 DLSS FG Unlocker',
}

/* Crisp 1.5px stroke monochrome SVG icons (100% inline, CSP 'self' compliant) */
export const icons = {
  setup: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 1.8 13.2 4v3.6c0 3.1-2.2 5.6-5.2 6.6-3-1-5.2-3.5-5.2-6.6V4L8 1.8Z"/><path d="m5.6 8 1.7 1.7 3.2-3.4"/></svg>`,
  brand: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2.5" y="2.5" width="19" height="19" rx="5.5"/><path d="M6.8 16.5V7.5h4.4M6.8 11.8h3.6"/><path d="m12.8 7.5 1.7 9 1.7-5.6 1.7 5.6 1.6-9"/></svg>`,
  play: `<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M4.2 2.8a.6.6 0 0 1 .9-.52l8.1 4.8a.6.6 0 0 1 0 1.04l-8.1 4.8a.6.6 0 0 1-.9-.52V2.8Z"/></svg>`,
  stop: `<svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><rect x="3.5" y="3.5" width="9" height="9" rx="1.2"/></svg>`,
  shaders: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2.2 13.5 5.4v5.2L8 13.8 2.5 10.6V5.4L8 2.2Z"/><path d="M2.5 5.4 8 8.6l5.5-3.2M8 8.6v5.2"/></svg>`,
  settings: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true"><path d="M2.5 4.2h11M2.5 8h11M2.5 11.8h11"/><circle cx="5.5" cy="4.2" r="1.5" fill="var(--bg-elevated)"/><circle cx="10.5" cy="8" r="1.5" fill="var(--bg-elevated)"/><circle cx="6.8" cy="11.8" r="1.5" fill="var(--bg-elevated)"/></svg>`,
  runtimes: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2 13.5 5 8 8 2.5 5 8 2Z"/><path d="M2.5 8 8 11l5.5-3"/><path d="M2.5 11 8 14l5.5-3"/></svg>`,
  console: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="2" y="2.5" width="12" height="11" rx="1.8"/><path d="M4.8 6.4 7 8.4l-2.2 2M8.4 10.4h2.8"/></svg>`,
  palette: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" aria-hidden="true"><circle cx="8" cy="8" r="5.8"/><path d="M8 2.2a5.8 5.8 0 0 1 0 11.6V2.2Z" fill="currentColor"/></svg>`,
  search: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true"><circle cx="7.2" cy="7.2" r="4.5"/><path d="m10.8 10.8 2.8 2.8"/></svg>`,
  revert: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5.5H10a3.5 3.5 0 1 1 0 7H6.5"/><path d="M6.2 3.2 3.8 5.5l2.4 2.3"/></svg>`,
  folder: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 4.2A1.2 1.2 0 0 1 3.2 3h3l1.3 1.5h5.3A1.2 1.2 0 0 1 14 5.7v6.1a1.2 1.2 0 0 1-1.2 1.2H3.2A1.2 1.2 0 0 1 2 11.8V4.2Z"/></svg>`,
  copy: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.2"/><path d="M10.5 5.5V3.7A1.2 1.2 0 0 0 9.3 2.5H3.7a1.2 1.2 0 0 0-1.2 1.2v5.6a1.2 1.2 0 0 0 1.2 1.2h1.8"/></svg>`,
  check: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m3.5 8.4 3 3 6-6.4"/></svg>`,
  shieldCheck: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2 13 4v4c0 3.1-2.1 5.1-5 6-2.9-.9-5-2.9-5-6V4l5-2Z"/><path d="m5.8 8.1 1.5 1.5 3.1-3.3"/></svg>`,
  chevron: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m4.5 6.2 3.5 3.6 3.5-3.6"/></svg>`,
  close: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true"><path d="m4.2 4.2 7.6 7.6M11.8 4.2l-7.6 7.6"/></svg>`,
  spark: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2.2v11.6M2.2 8h11.6M4.2 4.2l7.6 7.6M11.8 4.2l-7.6 7.6"/></svg>`,
  refresh: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M13 8a5 5 0 1 1-1.3-3.4L13 6"/><path d="M13 2.8V6H9.8"/></svg>`,
  download: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 2.5v7.8M5 7.5 8 10.6l3-3.1M3 13h10"/></svg>`,
  upload: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 10.5V2.7M5 5.6 8 2.5l3 3.1M3 13h10"/></svg>`,
  info: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true"><circle cx="8" cy="8" r="5.8"/><path d="M8 7.3v3.5"/><circle cx="8" cy="5.1" r=".6" fill="currentColor" stroke="none"/></svg>`,
  arrowRight: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.5 8h9M8.8 4.2 12.5 8l-3.7 3.8"/></svg>`,
  chat: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M1.8 3.6A1.4 1.4 0 0 1 3.2 2.2h6.2a1.4 1.4 0 0 1 1.4 1.4v3.8a1.4 1.4 0 0 1-1.4 1.4H5.6L3.2 10.6V8.8A1.4 1.4 0 0 1 1.8 7.4V3.6Z"/><path d="M12.6 5.6h.2a1.4 1.4 0 0 1 1.4 1.4v3.6a1.4 1.4 0 0 1-1.4 1.4v1.8l-2.4-1.8H7.8a1.4 1.4 0 0 1-1.3-.9"/></svg>`,
  kofi: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2.2 4.4h9v5.2a3 3 0 0 1-3 3h-3a3 3 0 0 1-3-3V4.4Z"/><path d="M11.2 5.6h.9a1.9 1.9 0 0 1 0 3.8h-1"/><path d="M6.7 10.2S4.6 9 4.6 7.6a1.05 1.05 0 0 1 2.1-.4 1.05 1.05 0 0 1 2.1.4c0 1.4-2.1 2.6-2.1 2.6Z" fill="currentColor" stroke="none"/></svg>`,
  winMin: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true"><path d="M3.5 8.5h9"/></svg>`,
  winMax: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><rect x="3.5" y="3.5" width="9" height="9" rx="1"/></svg>`,
  winRestore: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.35" aria-hidden="true"><rect x="3.2" y="5" width="7.8" height="7.8" rx="1"/><path d="M5.5 5V3.8a1 1 0 0 1 1-1h5.8a1 1 0 0 1 1 1v5.8a1 1 0 0 1-1 1H11"/></svg>`,
  winClose: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.45" stroke-linecap="round" aria-hidden="true"><path d="m4 4 8 8M12 4l-8 8"/></svg>`,
}
