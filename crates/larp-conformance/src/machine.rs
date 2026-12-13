//! The wave: lanes, EXEC mask, vector registers — and the one cross-lane op
//! the harness models (`ds_swizzle_b32`), in both of its lives.
//!
//! `by_hash/rules.rs` in `larp-shader` holds the rule: the ISA reads
//! `thread_valid[j] ? data[j] : 0` — a source lane outside EXEC contributes
//! zero — while the translation's non-ISA form reads the source register
//! whatever EXEC says. Since the v10.0.3 default every program takes the
//! ISA semantics (the tree's `ISA` constant), with per-hash entries
//! narrowing it off where a host proved a problem; the v0.6.4 tree ran the
//! non-ISA form for every program but one. This module makes that
//! difference measurable instead of anecdotal.

/// A wave of lanes with its EXEC mask and vector registers.
pub struct Wave {
    pub lanes: usize,
    /// Active-lane mask; lanes above 64 cannot exist in this model (the ISA's
    /// waves are 32 or 64).
    pub exec: u64,
    /// `v[reg][lane]` — raw f32 bits per lane per register.
    pub v: Vec<Vec<u32>>,
}

/// The swizzle addressing the harness models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwizzleKind {
    /// Source lane is `dst XOR mask` (the quad-shuffle family the buggy
    /// `CS_AlphTransmissionPrefilterMip` program used: xor 4, 8, 16).
    Xor(u8),
    /// Source lane is `dst + offset`.
    Rotate(u8),
}

impl SwizzleKind {
    fn source_lane(&self, dst: usize, lanes: usize) -> usize {
        let mask = lanes - 1; // lanes are a power of two
        match self {
            SwizzleKind::Xor(m) => dst ^ (*m as usize & mask),
            SwizzleKind::Rotate(o) => (dst + *o as usize) & mask,
        }
    }
}

impl Wave {
    pub fn new(lanes: usize, exec: u64, v: Vec<Vec<u32>>) -> Self {
        assert!(lanes == 32 || lanes == 64, "waves are 32 or 64 lanes");
        Wave { lanes, exec, v }
    }

    /// `ds_swizzle_b32` over one register, for the whole wave.
    ///
    /// `exec_semantics: true` is the ISA: a source lane outside EXEC reads as
    /// zero (`thread_valid[j] ? data[j] : 0`). `false` is what a translation
    /// that ignores EXEC produces: the register's raw contents either way.
    pub fn swizzle(&self, reg: usize, kind: SwizzleKind, exec_semantics: bool) -> Vec<u32> {
        (0..self.lanes)
            .map(|dst| {
                let src = kind.source_lane(dst, self.lanes);
                let valid = !exec_semantics || ((self.exec >> src) & 1) == 1;
                if valid {
                    self.v[reg][src]
                } else {
                    0
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave4(exec: u64, vals: [u32; 4]) -> Wave {
        Wave {
            lanes: 4,
            exec,
            v: vec![vals.to_vec()],
        }
    }

    #[test]
    fn swizzle_with_exec_semantics() {
        // lanes 0..3 hold 10, 20, 30, 40; EXEC = lanes 0 and 2 active.
        // xor 1 pairs (0,1) and (2,3): lanes 0 and 2 read lanes 1 and 3 —
        // outside EXEC, so the ISA says zero. Lanes 1 and 3 read active
        // lanes 0 and 2 (10 and 30).
        let w = wave4(0b0101, [10, 20, 30, 40]);
        assert_eq!(w.swizzle(0, SwizzleKind::Xor(1), true), vec![0, 10, 0, 30]);
        // without the semantics every lane reads its pair's raw contents
        assert_eq!(
            w.swizzle(0, SwizzleKind::Xor(1), false),
            vec![20, 10, 40, 30]
        );
    }

    #[test]
    fn rotate_wraps() {
        // rotate(1): each lane reads its +1 neighbour, wrapping
        let w = wave4(u64::MAX, [10, 20, 30, 40]);
        assert_eq!(
            w.swizzle(0, SwizzleKind::Rotate(1), true),
            vec![20, 30, 40, 10]
        );
    }

    #[test]
    fn full_exec_makes_both_semantics_agree() {
        let w = wave4(u64::MAX, [10, 20, 30, 40]);
        for kind in [SwizzleKind::Xor(1), SwizzleKind::Rotate(3)] {
            let a = w.swizzle(0, kind, true);
            let b = w.swizzle(0, kind, false);
            assert_eq!(a, b);
        }
    }
}
