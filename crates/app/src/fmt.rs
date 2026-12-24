//! Small Spanish number formatting helpers (decimal comma).

/// `13.4667` → `"13,47"`; whole numbers drop the decimals (`20.0` → `"20"`).
pub fn num(value: f64, max_decimals: usize) -> String {
    let text = format!("{value:.max_decimals$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text };
    text.replace('.', ",")
}

/// Signed value with an explicit `+` for positives, for expected-value displays.
pub fn signed(value: f64, decimals: usize) -> String {
    let s = num(value.abs(), decimals);
    if value > 1e-12 {
        format!("+{s}")
    } else if value < -1e-12 {
        format!("−{s}")
    } else {
        "0".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_with_decimal_comma_and_trims() {
        assert_eq!(num(13.4667, 2), "13,47");
        assert_eq!(num(20.0, 2), "20");
        assert_eq!(num(9.8, 2), "9,8");
        assert_eq!(num(0.0, 2), "0");
    }

    #[test]
    fn signed_values() {
        assert_eq!(signed(0.111, 2), "+0,11");
        assert_eq!(signed(-0.5, 2), "−0,5");
        assert_eq!(signed(0.0, 2), "0");
    }
}
