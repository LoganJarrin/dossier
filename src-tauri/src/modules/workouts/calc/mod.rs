//! Pure calculators ported from progress `lib/selectors.ts`. Every function is
//! deterministic: "today" is always a parameter. Numeric helpers reproduce
//! JavaScript rounding (`Math.round`, `toFixed`) so figures match exactly.

pub mod body;
pub mod dates;
pub mod diet;
pub mod gain;
pub mod program;
pub mod review;
pub mod rotation;
pub mod sets;
pub mod strength;

#[cfg(test)]
mod tests;

/// JavaScript `Math.round`: halves round toward +∞.
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// JavaScript `Number.prototype.toFixed` (ties round away from zero).
pub fn to_fixed(x: f64, digits: u32) -> String {
    let neg = x < 0.0;
    let scale = 10f64.powi(digits as i32);
    let scaled = (x.abs() * scale).round();
    let int_part = (scaled / scale).trunc();
    let frac = scaled - int_part * scale;
    let mut s = if digits == 0 {
        format!("{}", int_part as i64)
    } else {
        format!("{}.{:0width$}", int_part as i64, frac as i64, width = digits as usize)
    };
    if neg && scaled != 0.0 {
        s.insert(0, '-');
    }
    s
}

/// `+x.toFixed(d)` — round to `d` decimals the way progress did.
pub fn round_to(x: f64, digits: u32) -> f64 {
    to_fixed(x, digits).parse().unwrap_or(0.0)
}

/// JavaScript number → string for display (`${n}`): no trailing ".0", no "-0".
pub fn num_str(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    format!("{x}")
}

/// `${Math.round(x * 100) / 100}kg` from progress's rotation copy.
pub fn fmt_kg(x: f64) -> String {
    format!("{}kg", num_str(js_round(x * 100.0) / 100.0))
}
