//! Parse color settings supplied through Python.

use super::*;

/// Canonical `#RRGGBB(AA)` hex string from a Python sequence of 3–4
/// numbers (an RGBA value): floats must lie in [0, 1]; ints in [0, 255]
/// are scaled from the CSS convention (bools rejected).
pub(super) fn py_rgba_hex(field: &str, value: &Bound<'_, PyAny>) -> PyResult<String> {
    let items: Vec<Bound<'_, PyAny>> = value.try_iter()?.collect::<PyResult<_>>()?;
    if items.len() != 3 && items.len() != 4 {
        return Err(PyValueError::new_err(format!(
            "{field} as an RGBA value takes 3 or 4 numbers, got {}",
            items.len()
        )));
    }
    let mut out = Vec::with_capacity(4);
    for item in &items {
        if item.is_instance_of::<PyBool>() {
            return Err(PyValueError::new_err(format!(
                "{field}: color components must be numbers, not bools"
            )));
        }
        let channel = if let Ok(n) = item.extract::<i64>() {
            if !(0..=255).contains(&n) {
                return Err(PyValueError::new_err(format!(
                    "{field}: integer color components must be in 0..=255, got {n}"
                )));
            }
            n as f64 / 255.0
        } else {
            let f = item.extract::<f64>().map_err(|_| {
                PyValueError::new_err(format!("{field}: color components must be numbers"))
            })?;
            if !(0.0..=1.0).contains(&f) {
                return Err(PyValueError::new_err(format!(
                    "{field}: float color components must be in 0.0..=1.0, got {f}"
                )));
            }
            f
        };
        out.push(channel);
    }
    let to8 = |f: f64| (f * 255.0).round() as u8;
    let hex = if out.len() == 3 || out.last() == Some(&1.0) {
        format!("#{:02X}{:02X}{:02X}", to8(out[0]), to8(out[1]), to8(out[2]))
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            to8(out[0]),
            to8(out[1]),
            to8(out[2]),
            to8(out[3])
        )
    };
    Ok(hex)
}

/// A concrete color from any accepted spec: a color string (hex, greyNN,
/// name) or an RGBA value sequence. Python `None` is rejected here (it
/// blanks whole theme elements, which a per-level color cannot).
pub(super) fn py_color_rgba(field: &str, value: &Bound<'_, PyAny>) -> PyResult<Rgba> {
    if value.is_none() {
        return Err(PyValueError::new_err(format!(
            "{field}: None blanks a theme element; manual colors need a concrete value"
        )));
    }
    let spec = match value.extract::<String>() {
        Ok(s) => s,
        Err(_) => py_rgba_hex(field, value)?,
    };
    crate::build::parse_color(&spec).map_err(|e| PyValueError::new_err(format!("{field}: {e}")))
}

/// One theme element's color setting: Python `None` (or "none"/"blank")
/// blanks the element; a color string or RGBA value sets the color.
/// One theme element's color setting: Python `None` (or "none"/"blank")
/// blanks the element; a color string or RGBA value sets the color.
pub(super) fn py_chrome_color(
    field: &str,
    value: &Bound<'_, PyAny>,
) -> PyResult<Option<ChromeColor>> {
    if value.is_none() {
        return Ok(Some(ChromeColor::Blank));
    }
    if let Ok(s) = value.extract::<String>() {
        let lower = s.trim().to_lowercase();
        if lower == "none" || lower == "blank" {
            return Ok(Some(ChromeColor::Blank));
        }
        crate::build::parse_color(&s)
            .map_err(|e| PyValueError::new_err(format!("theme {field}: {e}")))?;
        return Ok(Some(ChromeColor::Spec(s)));
    }
    Ok(Some(ChromeColor::Spec(py_rgba_hex(
        &format!("theme {field}"),
        value,
    )?)))
}

/// An optional theme color parameter (omitted = unspecified).
pub(super) fn chrome_opt(
    field: &str,
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<ChromeColor>> {
    match value {
        None => Ok(None),
        Some(v) => py_chrome_color(field, v),
    }
}

/// The raw color setting for a getter: `None` (unset), `"none"`
/// (blanked), or the spec string.
pub(super) fn chrome_setting(setting: &Option<ChromeColor>) -> Option<String> {
    match setting {
        None => None,
        Some(ChromeColor::Blank) => Some("none".into()),
        Some(ChromeColor::Spec(s)) => Some(s.clone()),
    }
}
