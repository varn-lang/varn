use vn_core::intrinsic_ops::math::MathOp;

#[vn_macros::jit_slow(field = "math_floor")]
pub(crate) extern "C" fn jit_math_floor(x: f64) -> f64 {
    MathOp::Floor.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_ceil")]
pub(crate) extern "C" fn jit_math_ceil(x: f64) -> f64 {
    MathOp::Ceil.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_round")]
pub(crate) extern "C" fn jit_math_round(x: f64) -> f64 {
    MathOp::Round.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_sin")]
pub(crate) extern "C" fn jit_math_sin(x: f64) -> f64 {
    MathOp::Sin.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_cos")]
pub(crate) extern "C" fn jit_math_cos(x: f64) -> f64 {
    MathOp::Cos.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_tan")]
pub(crate) extern "C" fn jit_math_tan(x: f64) -> f64 {
    MathOp::Tan.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_log")]
pub(crate) extern "C" fn jit_math_log(x: f64) -> f64 {
    MathOp::Log.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_exp")]
pub(crate) extern "C" fn jit_math_exp(x: f64) -> f64 {
    MathOp::Exp.apply(x, &[])
}

#[vn_macros::jit_slow(field = "math_pow")]
pub(crate) extern "C" fn jit_math_pow(x: f64, y: f64) -> f64 {
    MathOp::Pow.apply(x, &[y])
}
