//! PHP's `round()` and `number_format()`, for the ICS `GEO` property (the PHP twin's
//! `IcsGenerator::coordinate()`).

fn power_of_ten(power: i32) -> f64 {
    let mut result = 1.0;
    for _ in 0..power {
        result *= 10.0;
    }
    result
}

/// PHP 8.4's `round($value, $places)` (`_php_math_round`, half away from zero, with its
/// pre-rounding check), for `places` from 0 to 22.
pub(crate) fn round(value: f64, places: i32) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let exponent = power_of_ten(places.clamp(0, 22));
    let scaled = value * exponent;
    let (mut integral, next) = if value >= 0.0 {
        let floor = scaled.floor();
        (floor, floor + 1.0)
    } else {
        let ceil = scaled.ceil();
        (ceil, ceil - 1.0)
    };
    #[allow(clippy::float_cmp)] // PHP compares exactly: the correction applies only to an exact hit.
    if next / exponent == value {
        integral = next;
    }
    if integral.abs() >= 1e16 {
        return value;
    }
    let edge = ((integral + 0.5f64.copysign(integral)) / exponent).abs();
    if value.abs() >= edge {
        integral += 1.0f64.copysign(integral);
    }
    integral / exponent
}

/// PHP's `number_format($value, $decimals, '.', '')`: rounded half up, no thousands separator,
/// and no minus sign on a value that rounds to zero.
pub(crate) fn number_format(value: f64, decimals: i32) -> String {
    let rounded = round(value, decimals);
    let places = usize::try_from(decimals.max(0)).unwrap_or(0);
    let text = format!("{:.places$}", rounded.abs());
    let zero = text.bytes().all(|byte| byte == b'0' || byte == b'.');
    if rounded < 0.0 && !zero {
        format!("-{text}")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rounds_like_php() {
        assert_eq!(number_format(48.123_456_5, 6), "48.123457");
        assert_eq!(number_format(-0.000_000_4, 6), "0.000000");
        assert_eq!(number_format(-0.000_004_9, 6), "-0.000005");
        assert_eq!(number_format(1.0, 0), "1");
        assert!(round(f64::NAN, 2).is_nan());
        assert_eq!(round(1e20, 6).to_string(), 1e20.to_string());
    }
}
