//! C `printf` number formats the firmware replies use and Rust's `format!` does not provide directly.

/// `%g` (6 significant digits, trailing zeros removed, exponent form when the exponent is < -4 or >= 6).
pub fn g(value: f64) -> String {
    g_precision(value, 6)
}

/// `%.<precision>g`.
pub fn g_precision(value: f64, precision: usize) -> String {
    if value.is_nan() {
        return if value.is_sign_negative() { "-nan".into() } else { "nan".into() };
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let p = precision.max(1);
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    // Exponent after rounding to p significant digits.
    let sci = format!("{:.*e}", p - 1, value);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if exp < -4 || exp >= p as i32 {
        let mantissa = strip_zeros(mantissa);
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    let decimals = (p as i32 - 1 - exp).max(0) as usize;
    strip_zeros(&format!("{value:.decimals$}"))
}

fn strip_zeros(text: &str) -> String {
    if !text.contains('.') {
        return text.to_owned();
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `%f` of a C `float` promoted to double (6 decimals).
pub fn f(value: f32) -> String {
    format!("{:.6}", f64::from(value))
}

/// `%W.Pf` through the console printf: [`xf`] right-aligned in `width` characters.
pub fn xfw(value: f64, width: usize, precision: usize) -> String {
    format!("{:>width$}", xf(value, precision))
}

/// `%g` or `%.<precision>f` through the firmware's console `printf` (`OutputStream::printf` -> `xvformat`,
/// `libs/xformatc.c`): `g` is the same as `f` there, with 6 decimals by default; the value is rounded by adding
/// half a unit of the last digit and truncating; NaN, infinities and subnormals print `nan`, `inf` and `sub`
/// without a sign; a negative value that rounds to zero keeps its minus sign.
pub fn xf(value: f64, precision: usize) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return "inf".into();
    }
    if value.is_subnormal() {
        return "sub".into();
    }
    let scale = 10f64.powi(i32::try_from(precision).unwrap_or(6));
    let negative = value < 0.0;
    let (int_part, mut frac) = if negative {
        let v = value - 0.5 / scale;
        let i = v.trunc();
        (-i, -(v - i))
    } else {
        let v = value + 0.5 / scale;
        let i = v.trunc();
        (i, v - i)
    };
    frac *= scale;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (int_part, frac) = (int_part as u64, frac as u64);
    let sign = if negative { "-" } else { "" };
    if precision == 0 {
        format!("{sign}{int_part}")
    } else {
        format!("{sign}{int_part}.{frac:0precision$}")
    }
}

/// `%g` through the console `printf`: [`xf`] with 6 decimals.
pub fn xg(value: f64) -> String {
    xf(value, 6)
}

#[cfg(test)]
mod tests {
    use super::{g, xf, xg};

    #[test]
    fn matches_the_console_printf() {
        assert_eq!(xg(1000.0), "1000.000000");
        assert_eq!(xg(f64::from(200.0_f32 / 3.0)), "66.666664");
        assert_eq!(xg(0.0), "0.000000");
        assert_eq!(xg(-0.000_000_1), "-0.000000");
        assert_eq!(xg(-2.25), "-2.250000");
        assert_eq!(xg(f64::NAN), "nan");
        assert_eq!(xg(f64::NEG_INFINITY), "inf");
        assert_eq!(xf(1.23456, 2), "1.23");
        assert_eq!(xf(2.5, 0), "3");
    }

    #[test]
    fn matches_c_printf_g() {
        assert_eq!(g(1000.0), "1000");
        assert_eq!(g(66.666_666_67), "66.6667");
        assert_eq!(g(0.0), "0");
        assert_eq!(g(1_000_000.0), "1e+06");
        assert_eq!(g(0.000_01), "1e-05");
        assert_eq!(g(0.5), "0.5");
        assert_eq!(g(-2.25), "-2.25");
        assert_eq!(g(123_456.7), "123457");
    }
}
