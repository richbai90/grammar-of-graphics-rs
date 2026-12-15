//! Plot colors preparation.

use super::*;

/// Parse a color from a spec value: R-style names, #hex, or an error.
pub fn color_from_value(v: &Value) -> GogResult<crate::scale::Rgba> {
    match v {
        Value::Num(n) => {
            // Greyscale by number in [0, 1].
            let g = n.clamp(0.0, 1.0);
            Ok([g, g, g, 1.0])
        }
        Value::Str(s) => parse_color(s),
        _ => Err(GogError::Spec("invalid color value".into())),
    }
}

/// Parse an R-style color name or #hex string into RGBA.
pub fn parse_color(s: &str) -> GogResult<crate::scale::Rgba> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let (r, g, b, a) = match hex.len() {
            3 => {
                let v = |c: char| {
                    u8::from_str_radix(&c.to_string(), 16)
                        .ok()
                        .map(|x| (x * 17) as f64 / 255.0)
                };
                let mut it = hex.chars();
                match (
                    it.next().and_then(v),
                    it.next().and_then(v),
                    it.next().and_then(v),
                ) {
                    (Some(r), Some(g), Some(b)) => (r, g, b, 1.0),
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok();
                let g = u8::from_str_radix(&hex[2..4], 16).ok();
                let b = u8::from_str_radix(&hex[4..6], 16).ok();
                match (r, g, b) {
                    (Some(r), Some(g), Some(b)) => {
                        (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
                    }
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok();
                let g = u8::from_str_radix(&hex[2..4], 16).ok();
                let b = u8::from_str_radix(&hex[4..6], 16).ok();
                let a = u8::from_str_radix(&hex[6..8], 16).ok();
                match (r, g, b, a) {
                    (Some(r), Some(g), Some(b), Some(a)) => (
                        r as f64 / 255.0,
                        g as f64 / 255.0,
                        b as f64 / 255.0,
                        a as f64 / 255.0,
                    ),
                    _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
                }
            }
            _ => return Err(GogError::Spec(format!("bad hex color {s:?}"))),
        };
        return Ok([r, g, b, a]);
    }
    // "greyNN" / "grayNN" percentage greys.
    let grey = s
        .strip_prefix("grey")
        .or_else(|| s.strip_prefix("gray"))
        .filter(|rest| rest.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty());
    if let Some(pct) = grey {
        let g: f64 = pct
            .parse::<f64>()
            .map_err(|_| GogError::Spec(format!("bad grey level {s:?}")))?;
        if !(0.0..=100.0).contains(&g) {
            return Err(GogError::Spec(format!(
                "grey level {g} out of range 0..100"
            )));
        }
        let v = g / 100.0;
        return Ok([v, v, v, 1.0]);
    }
    match s.to_ascii_lowercase().as_str() {
        "black" => Ok([0.0, 0.0, 0.0, 1.0]),
        "white" => Ok([1.0, 1.0, 1.0, 1.0]),
        "red" => Ok([0.804, 0.0, 0.0, 1.0]),
        "green" => Ok([0.0, 0.502, 0.0, 1.0]),
        "blue" => Ok([0.0, 0.0, 0.804, 1.0]),
        "yellow" => Ok([1.0, 0.808, 0.0, 1.0]),
        "orange" => Ok([1.0, 0.45, 0.0, 1.0]),
        "purple" => Ok([0.502, 0.0, 0.502, 1.0]),
        "steelblue" => Ok([0.275, 0.478, 0.702, 1.0]),
        "transparent" => Ok([0.0, 0.0, 0.0, 0.0]),
        other => Err(GogError::Spec(format!(
            "unknown color {other:?}; use a hex value or a common color name"
        ))),
    }
}
