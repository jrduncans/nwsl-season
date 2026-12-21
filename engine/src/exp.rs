//! e^x to the same last digit everywhere: in this program, in browsers, and in Go.

use std::f64::consts::LOG2_E;

/// The same steps as Go's `math.Exp` on ARM, where the site is built. `f64::exp` is
/// as accurate, but its last digit can differ, and some pages show every digit. It also
/// differs between a Mac and WebAssembly, and that is enough to change which score a
/// random number gives, so a page and a visitor's browser could disagree.
#[allow(
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    reason = "as Go writes them"
)]
pub(crate) fn exp(x: f64) -> f64 {
    const LN2_HI: f64 = 6.93147180369123816490e-01;
    const LN2_LO: f64 = 1.90821492927058770002e-10;
    const P1: f64 = 1.66666666666666657415e-01;
    const P2: f64 = -2.77777777770155933842e-03;
    const P3: f64 = 6.61375632143793436117e-05;
    const P4: f64 = -1.65339022054652515390e-06;
    const P5: f64 = 4.13813679705723846039e-08;
    assert!(x.abs() < 700.0, "e^{x} is too large or small");
    if x.abs() < f64::powi(2.0, -28) {
        return 1.0 + x;
    }
    // x = k ln 2 + r, where r is at most half of ln 2.
    let k = LOG2_E.mul_add(x, 0.5_f64.copysign(x)).trunc();
    let high = (-k).mul_add(LN2_HI, x);
    let low = k * LN2_LO;
    let r = high - low;
    let t = r * r;
    let p = P5
        .mul_add(t, P4)
        .mul_add(t, P3)
        .mul_add(t, P2)
        .mul_add(t, P1);
    let c = (-t).mul_add(p, r);
    let y = 1.0 - ((low - (r * c) / (2.0 - c)) - high);
    y * 2_f64.powi(k as i32)
}

#[cfg(test)]
mod tests {
    use super::exp;

    /// From Go 1.27 on ARM. `f64::exp` on a Mac gives another last digit for some.
    #[test]
    fn it_has_the_last_digit_that_go_has() {
        for (x, go) in [
            (0xbfb5_0369_d036_9d03, 0x3fed_7a6e_555f_790a),
            (0xbfb0_8888_8888_8889, 0x3fed_ffa7_e5c9_e9ca),
            (0x4072_ed17_58e2_1965, 0x5b3d_5488_8e77_b50e),
        ] {
            let x = f64::from_bits(x);
            assert_eq!(exp(x).to_bits(), go, "e^{x}");
        }
        assert_eq!(exp(0.0).to_bits(), 1_f64.to_bits());
    }
}
