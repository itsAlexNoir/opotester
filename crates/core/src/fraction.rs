//! Exact non-negative fraction, used for the penalty per wrong answer so that `1/3` is exact.

use std::fmt;
use std::str::FromStr;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

/// A fraction `num/den` with `den > 0`, kept in lowest terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    num: u32,
    den: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FractionError {
    #[error("fracción no válida: «{0}» (se espera «a/b» o un decimal como 0.25)")]
    Invalid(String),
    #[error("el denominador no puede ser 0")]
    ZeroDenominator,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Fraction {
    pub const ZERO: Fraction = Fraction { num: 0, den: 1 };

    pub fn new(num: u32, den: u32) -> Result<Self, FractionError> {
        if den == 0 {
            return Err(FractionError::ZeroDenominator);
        }
        let g = gcd(num, den).max(1);
        Ok(Self { num: num / g, den: den / g })
    }

    pub fn num(self) -> u32 {
        self.num
    }

    pub fn den(self) -> u32 {
        self.den
    }

    pub fn to_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// Parses a decimal such as `0.25` (up to 4 decimals) exactly.
    fn from_decimal(text: &str) -> Result<Self, FractionError> {
        let bad = || FractionError::Invalid(text.to_string());
        let (int, frac) = text.split_once('.').unwrap_or((text, ""));
        if frac.len() > 4 || int.is_empty() && frac.is_empty() {
            return Err(bad());
        }
        if !int.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        let scale = 10u32.pow(frac.len() as u32);
        let int: u32 = if int.is_empty() { 0 } else { int.parse().map_err(|_| bad())? };
        let frac: u32 = if frac.is_empty() { 0 } else { frac.parse().map_err(|_| bad())? };
        Self::new(int.checked_mul(scale).and_then(|v| v.checked_add(frac)).ok_or_else(bad)?, scale)
    }
}

impl FromStr for Fraction {
    type Err = FractionError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        match s.split_once('/') {
            Some((a, b)) => {
                let a = a.trim().parse().map_err(|_| FractionError::Invalid(s.to_string()))?;
                let b = b.trim().parse().map_err(|_| FractionError::Invalid(s.to_string()))?;
                Self::new(a, b)
            }
            None => Self::from_decimal(s),
        }
    }
}

impl fmt::Display for Fraction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

impl Serialize for Fraction {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Fraction {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Fraction;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("una fracción «a/b» o un número decimal no negativo")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Fraction, E> {
                v.parse().map_err(E::custom)
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Fraction, E> {
                let n = u32::try_from(v).map_err(E::custom)?;
                Fraction::new(n, 1).map_err(E::custom)
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Fraction, E> {
                if !v.is_finite() || v < 0.0 {
                    return Err(E::custom("la fracción debe ser un número no negativo"));
                }
                // Shortest round-trip decimal text, so 0.25 stays exactly 1/4.
                format!("{v}").parse().map_err(E::custom)
            }
        }
        d.deserialize_any(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fraction_text_and_reduces() {
        let f: Fraction = "2/6".parse().unwrap();
        assert_eq!((f.num(), f.den()), (1, 3));
        assert_eq!(f.to_string(), "1/3");
    }

    #[test]
    fn parses_decimals_exactly() {
        let f: Fraction = "0.25".parse().unwrap();
        assert_eq!((f.num(), f.den()), (1, 4));
        assert_eq!("0".parse::<Fraction>().unwrap(), Fraction::ZERO);
    }

    #[test]
    fn rejects_garbage() {
        assert!("".parse::<Fraction>().is_err());
        assert!("a/b".parse::<Fraction>().is_err());
        assert!("1/0".parse::<Fraction>().is_err());
        assert!("-1/3".parse::<Fraction>().is_err());
        assert!("0.33333".parse::<Fraction>().is_err());
    }

    #[test]
    fn json_accepts_string_and_number_and_roundtrips_as_string() {
        let a: Fraction = serde_json::from_str("\"1/3\"").unwrap();
        let b: Fraction = serde_json::from_str("0.25").unwrap();
        let c: Fraction = serde_json::from_str("1").unwrap();
        assert_eq!(a.to_string(), "1/3");
        assert_eq!(b.to_string(), "1/4");
        assert_eq!(c.to_string(), "1/1");
        assert_eq!(serde_json::to_string(&a).unwrap(), "\"1/3\"");
    }
}
