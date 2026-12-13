# larp-conformance — the provability layer

FineWine v0.6.x fixes wrong-rendering shaders **by name** (`by_hash/` code
patches, lowering rules, and `shaders/replace/` hand-written HLSL). This crate
is the other half: it **measures** translation semantics against a reference
model, so "99.99% shaders" becomes a number.

Five pieces, all pure `std` — runs on any host, GPU or not:

| module | what it does |
|---|---|
| `ulp` | exact ULP distance, integer keys only |
| `ops`/`machine`/`precision` | console-ISA reference semantics (mad two-step, denormals, canonical NaN, approximation-family rcp/rsq, EXEC-aware `ds_swizzle`) + per-opcode tolerance table |
| `policy` | host policy models: the v10 tree default (ISA swizzle, what the tree computes since the v10.0.3 flip), the v0.6.4 shape it replaced, `LARP_HOST_FLOAT=1`, fast-math-all |
| `differential` | the fuzzer: random programs × operand classes × partial waves, reference vs candidate, ULP histogram + worst-case repro; failing pairs are split **root** (the op's own computation diverged for its actual inputs) from **propagated** (inputs already diverged, the op itself correct) |
| `corpus` | remaps the repo's own knowledge (107 replacements + by_hash tables) into a machine-readable regression manifest |
| `tier` | small-PC policy: one `TierProfile` deriving workers/budgets/cache/FG per tier, emitted as `LARP_*` knobs the existing binary already reads |

## Run it

```sh
cargo test -p larp-conformance            # the whole harness + corpus scan of the repo
cargo run --release -p larp-conformance --example conformance_demo -- --repo ../..
cargo run -p larp-conformance --bin larp-tiers -- --vram-mb 6144 --ram-mb 16384 --uma --vendor amd --threads 12 --shell ps
```

`conformance_demo` writes `conformance-out/` (report, JSON, corpus manifest).

## What the numbers mean

- **pass rate** (the *trace* view) — share of compared *value pairs* within
  the per-opcode tolerance, end to end, under the fuzzed operand mix
  (subnormal/NaN-heavy on purpose). An upstream divergence charges every op
  after it.
- **op pass rate** (the *root* view) — the same share charging only pairs
  whose op's own computation diverged for the inputs it actually received
  (the reference, run on those inputs, disagrees). This is the number that
  names a mis-lowered instruction; propagation bills nobody.
- **shader_conformance** — `verified_within_tolerance / total_unique_shaders`.
  Zero until the oracle is wired to real translated DXIL (`LARP_SHADER_SAVE`
  dumps) — the report says so instead of rounding up.
- **by-op tallies** — which op family diverges under which policy: the data
  for choosing strict vs fast per *opcode*, not per GPU.

## The snapshot this release carries (20,000 cases, 10 steps, 32 lanes)

| policy | trace | op (root) | NaN-mis |
|---|---|---|---|
| v10 tree default (ISA swizzle, modelled) | 97.92% | **100.0000%** (0 roots in 6.4M pairs) | 0 |
| v0.6.4 shape (swizzle off, modelled) | 75.31% | 84.54% | 296,056 |
| `LARP_HOST_FLOAT=1` (modelled) | 68.04% | 79.39% | 698,760 |
| fast-math all levers | 63.79% | 74.29% | 751,979 |

The v10 default's whole trace residual is the rcp approximation-family
question (the console computes a 22-bit-family reciprocal, the tree emits
IEEE exact division per upstream `larpcity/larp` #3251): ≤4 ULP at the site,
inside the family tolerance, carried downstream into exact-tolerance ops.
The root accounting caught the v0.7 model's own quantize-carry bug in finding
that (the lone mathematically impossible "root" was the model, not the
translator — fixed in this port).

## Integration points (the v0.7 wiring, in order)

1. **CI** (today, zero risk): one workflow, `cargo test -p larp-conformance`.
   The repo currently has no build/test CI at all; this is the cheapest win.
2. **Calibration** (one Windows box): capture one `LARP_SHADER_SAVE` DXIL dump
   per op family, replace the modelled policies' assumptions (e.g. what AMD
   strict actually emits for `v_rcp`) with facts; one hardware rcp/rsq trace
   replaces the 22-bit approximation-family model with the real bound.
3. **Corpus regression**: every corpus manifest entry = a program whose
   translation must keep passing the oracle; the manifest is the input list.
4. **Per-opcode ladder**: `precision::tolerance_for` grows a fallback tier
   (strict → relaxed → emulated), consulted by the translator before any
   panic path is reachable.

## Provenance rules used in this crate

Every constant states where it comes from: repo-documented (7,680 MiB UMA
budget, 6-worker burst scaling, 44% VRAM target, 192–768 MiB mips, Wave32
RDNA default, 24-worker ceiling) vs **ours** (unmarked worker counts for
low/mid tiers, 33% placeholder target, DRS floor). Modelled policies carry a
calibration TODO until one DXIL dump makes them fact.
