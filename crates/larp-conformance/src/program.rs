//! Random program generation: the fuzzer's material. A program is a sequence
//! of steps over eight registers, chained arbitrarily — chaining matters, it is
//! how one rounding decision lands inside another and becomes visible.

use crate::machine::Wave;
use crate::ops::Op;
use crate::rng::{sample_class, sample_f32_bits, Rng};

/// Registers per program.
pub const REGS: usize = 8;

/// One step: op, destination register, source registers (unused slots ignored).
#[derive(Clone, Debug)]
pub struct Step {
    pub op: Op,
    pub dst: usize,
    pub srcs: [usize; 3],
}

#[derive(Clone, Debug)]
pub struct Program {
    pub steps: Vec<Step>,
}

fn random_op(rng: &mut Rng) -> Op {
    let menu: &[Op] = &[
        Op::AddF32,
        Op::MulF32,
        Op::MadF32,
        Op::RcpF32,
        Op::RsqF32,
        Op::MinF32,
        Op::MaxF32,
        Op::Med3F32,
        Op::CvtF16Roundtrip,
        Op::Swizzle(crate::machine::SwizzleKind::Xor(1)),
        Op::Swizzle(crate::machine::SwizzleKind::Rotate(1)),
    ];
    let op = *rng.pick(menu);
    match op {
        // swizzle masks worth exercising: the quad-shuffle family (4/8/16)
        // and small rotates
        Op::Swizzle(crate::machine::SwizzleKind::Xor(_)) => {
            let masks = [1u8, 4, 8, 16, 2, 32];
            Op::Swizzle(crate::machine::SwizzleKind::Xor(*rng.pick(&masks)))
        }
        Op::Swizzle(crate::machine::SwizzleKind::Rotate(_)) => {
            let offs = [1u8, 3, 7, 15, 31];
            Op::Swizzle(crate::machine::SwizzleKind::Rotate(*rng.pick(&offs)))
        }
        other => other,
    }
}

pub fn generate(rng: &mut Rng, steps: usize) -> Program {
    let steps = (0..steps)
        .map(|_| {
            let op = random_op(rng);
            let mut srcs = [0usize; 3];
            for s in srcs.iter_mut() {
                *s = rng.below(REGS as u64) as usize;
            }
            Step {
                op,
                dst: rng.below(REGS as u64) as usize,
                srcs,
            }
        })
        .collect();
    Program { steps }
}

/// A wave to run a program on: a random EXEC mask (partial waves are the
/// interesting ones) and per-lane operand-class-sampled registers.
pub fn init_wave(rng: &mut Rng, lanes: usize) -> Wave {
    let mask = (lanes - 1) as u64;
    let mut exec = rng.next_u64() & mask;
    if exec.count_ones() == 0 {
        exec |= 1; // never a fully dead wave
    }
    let v = (0..REGS)
        .map(|_| {
            (0..lanes)
                .map(|_| {
                    let class = sample_class(rng);
                    sample_f32_bits(rng, class)
                })
                .collect()
        })
        .collect();
    Wave::new(lanes, exec, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_programs_are_sane() {
        let mut rng = Rng::new(3);
        for _ in 0..200 {
            let program = generate(&mut rng, 12);
            assert_eq!(program.steps.len(), 12);
            for step in &program.steps {
                assert!(step.dst < REGS);
                for s in step.srcs {
                    assert!(s < REGS);
                }
            }
            let wave = init_wave(&mut rng, 32);
            assert!(wave.exec.count_ones() >= 1);
            assert_eq!(wave.v.len(), REGS);
            for reg in &wave.v {
                assert_eq!(reg.len(), 32);
            }
        }
    }
}
