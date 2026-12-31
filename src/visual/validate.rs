//! Tier B (validator-only) engine checks. No engine code is executed here.

use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

fn err(field: impl AsRef<str>, message: impl Into<String>) -> FieldError {
    FieldError {
        field: field.as_ref().to_owned(),
        message: message.into(),
    }
}

fn object<'a>(value: &'a Value, field: &str) -> Result<&'a Map<String, Value>, Vec<FieldError>> {
    value
        .as_object()
        .ok_or_else(|| vec![err(field, format!("{field} must be a JSON object"))])
}

fn finite(value: &Value) -> bool {
    value.as_f64().is_some_and(f64::is_finite)
}

fn validate_smiles(s: &str) -> Vec<FieldError> {
    let mut out = Vec::new();
    if s.is_empty() {
        out.push(err("smiles", "SMILES must not be empty"));
        return out;
    }
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            out.push(err(
                "smiles",
                format!("whitespace not allowed in SMILES at position {i}"),
            ));
            return out;
        }
    }
    let bytes = s.as_bytes();
    let mut branches = 0usize;
    let mut bracket: Option<usize> = None;
    let mut rings: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => {
                if bracket.is_some() {
                    i += 1;
                    continue;
                }
                if i + 1 < bytes.len() && bytes[i + 1] == b')' {
                    out.push(err("smiles", format!("empty branch '()' at position {i}")));
                    return out;
                }
                branches += 1;
            }
            b')' => {
                if bracket.is_none() {
                    if branches == 0 {
                        out.push(err("smiles", format!("unmatched ')' at position {i}")));
                        return out;
                    }
                    branches -= 1;
                }
            }
            b'[' => {
                if bracket.is_none() {
                    bracket = Some(i);
                }
            }
            b']' => {
                if bracket.is_none() {
                    out.push(err("smiles", format!("unmatched ']' at position {i}")));
                    return out;
                }
                bracket = None;
            }
            b'%' => {
                if i + 2 >= bytes.len()
                    || !bytes[i + 1].is_ascii_digit()
                    || !bytes[i + 2].is_ascii_digit()
                {
                    out.push(err(
                        "smiles",
                        format!(
                            "invalid ring closure after '%' at position {i} (expected two digits)"
                        ),
                    ));
                    return out;
                }
                i += 2;
            }
            b'0'..=b'9' if bracket.is_none() => {
                let digit = bytes[i] - b'0';
                if let Some(pos) = rings.iter().position(|d| *d == digit) {
                    rings.remove(pos);
                } else {
                    rings.push(digit);
                }
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(start) = bracket {
        out.push(err(
            "smiles",
            format!("unclosed bracket atom starting at position {start}"),
        ));
    }
    if branches > 0 {
        out.push(err("smiles", "unclosed branch '('"));
    }
    if let Some(ring) = rings.iter().min() {
        out.push(err("smiles", format!("unclosed ring {ring}")));
    }
    out
}

fn chem(spec: &Value) -> Result<(), Vec<FieldError>> {
    let o = object(spec, "chem spec")?;
    let layout = o
        .get("layout")
        .and_then(Value::as_str)
        .unwrap_or("molecule");
    let mut errors = Vec::new();
    if !matches!(layout, "molecule" | "reaction") {
        errors.push(err(
            "layout",
            format!("unknown chem layout {layout:?} (expected \"molecule\" or \"reaction\")"),
        ));
        return Err(errors);
    }
    if layout == "molecule" {
        let smiles = o.get("smiles").and_then(Value::as_str).unwrap_or("");
        errors.extend(validate_smiles(smiles).into_iter().map(|mut e| {
            e.field = "smiles".to_owned();
            e
        }));
    } else {
        for side in ["reactants", "products"] {
            if !o
                .get(side)
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                errors.push(err(
                    side,
                    format!("{side}: must not be empty for reaction layout"),
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

const CHART_MARKS: &[&str] = &[
    "bar",
    "line",
    "area",
    "point",
    "circle",
    "square",
    "tick",
    "rect",
    "rule",
    "text",
    "boxplot",
    "errorbar",
    "errorband",
    "arc",
    "trail",
];

fn has_inline_data(value: &Value) -> bool {
    let Some(o) = value.as_object() else {
        return false;
    };
    if o.get("data")
        .and_then(Value::as_object)
        .and_then(|d| d.get("values"))
        .is_some_and(Value::is_array)
    {
        return true;
    }
    for key in ["layer", "hconcat", "vconcat"] {
        if let Some(children) = o.get(key).and_then(Value::as_array)
            && children.iter().any(has_inline_data)
        {
            return true;
        }
    }
    o.get("spec").is_some_and(has_inline_data)
}

fn chart(spec: &Value) -> Result<(), Vec<FieldError>> {
    let root = if let Some(vl) = spec.get("vl") {
        object(vl, "spec.vl")?
    } else {
        object(spec, "chart spec")?
    };
    let mut errors = Vec::new();
    let data = root.get("data");
    if data.is_none() && !has_inline_data(&Value::Object(root.clone())) {
        errors.push(err("data", "chart spec requires inline data.values"));
    }
    if let Some(url) = data.and_then(|d| d.get("url")) {
        errors.push(err(
            "data.url",
            format!("external data URLs are not allowed (got {url})"),
        ));
    }
    if let Some(values) = data.and_then(|d| d.get("values")).and_then(Value::as_array)
        && values.len() > 5000
    {
        errors.push(err(
            "data.values",
            format!("exceeds maximum of 5000 rows (got {})", values.len()),
        ));
    }
    let composite = ["layer", "hconcat", "vconcat", "facet"]
        .iter()
        .any(|key| root.contains_key(*key));
    if let Some(mark) = root.get("mark") {
        let name = mark
            .as_str()
            .or_else(|| mark.get("type").and_then(Value::as_str));
        match name {
            Some(t) if CHART_MARKS.contains(&t) => {}
            Some(t) => errors.push(err("mark", format!("unsupported mark type {t:?}"))),
            None => errors.push(err(
                "mark",
                "must be a mark type string or object with \"type\"",
            )),
        }
        if !root
            .get("encoding")
            .and_then(Value::as_object)
            .is_some_and(|e| !e.is_empty())
        {
            errors.push(err(
                "encoding",
                "must be a non-empty object when \"mark\" is present",
            ));
        }
    } else if !composite {
        errors.push(err(
            "mark",
            "requires \"mark\" or a composite view (\"layer\", \"hconcat\", \"vconcat\", \"facet\")",
        ));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

const GEO_SCOPES: &[&str] = &[
    "world",
    "europe",
    "africa",
    "asia",
    "north-america",
    "south-america",
    "oceania",
    "middle-east",
    "custom",
];
const GEO_PROJECTIONS: &[&str] = &[
    "naturalEarth1",
    "natural-earth",
    "mercator",
    "orthographic",
    "equirectangular",
];

fn valid_iso(code: &str) -> bool {
    let code = code.trim().to_ascii_uppercase();
    (code.len() == 2 || code.len() == 3)
        && code
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b.is_ascii_digit())
}

fn geo(spec: &Value) -> Result<(), Vec<FieldError>> {
    let o = object(spec, "geo spec")?;
    let mut errors = Vec::new();
    let scope = o.get("scope").and_then(Value::as_str).unwrap_or("world");
    if !GEO_SCOPES.contains(&scope) {
        errors.push(err("scope", format!("unsupported scope {scope:?}")));
    }
    if let Some(projection) = o.get("projection").and_then(Value::as_str)
        && !GEO_PROJECTIONS.contains(&projection)
    {
        errors.push(err(
            "projection",
            format!("unsupported projection {projection:?}"),
        ));
    }
    if let Some(fit) = o.get("fit").and_then(Value::as_str)
        && !fit.is_empty()
        && fit != "auto"
        && fit != "scope"
    {
        errors.push(err(
            "fit",
            format!("unsupported fit {fit:?} (expected auto or scope)"),
        ));
    }
    let has_content = ["regions", "markers", "routes"].iter().any(|key| {
        o.get(*key)
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    });
    if !has_content {
        errors.push(err(
            "regions",
            "at least one of regions, markers, or routes is required",
        ));
    }
    if let Some(regions) = o.get("regions").and_then(Value::as_array) {
        for (i, region) in regions.iter().enumerate() {
            let Some(ro) = region.as_object() else {
                errors.push(err(format!("regions[{i}]"), "must be a JSON object"));
                continue;
            };
            let Some(id) = ro.get("id").and_then(Value::as_str) else {
                errors.push(err(format!("regions[{i}].id"), "is required"));
                continue;
            };
            if !valid_iso(id) {
                errors.push(err(
                    format!("regions[{i}].id"),
                    format!("{id:?} is not a valid ISO 3166-1 code"),
                ));
            }
            if let Some(value) = ro.get("value")
                && !finite(value)
            {
                errors.push(err(format!("regions[{i}].value"), "must be finite"));
            }
        }
    }
    if let Some(markers) = o.get("markers").and_then(Value::as_array) {
        for (i, marker) in markers.iter().enumerate() {
            let Some(mo) = marker.as_object() else {
                errors.push(err(format!("markers[{i}]"), "must be a JSON object"));
                continue;
            };
            if mo
                .get("id")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                errors.push(err(format!("markers[{i}].id"), "is required"));
            }
            let lon = mo.get("lon");
            let lat = mo.get("lat");
            if !lon.is_some_and(finite) || !lat.is_some_and(finite) {
                errors.push(err(format!("markers[{i}]"), "requires lon and lat"));
            } else if let (Some(lon), Some(lat)) =
                (lon.and_then(Value::as_f64), lat.and_then(Value::as_f64))
                && !((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat))
            {
                errors.push(err(
                    format!("markers[{i}]"),
                    "longitude or latitude out of range",
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

const WAVE_CHARS: &str = "01pPnNlLhHzx=.|23456789du";

fn wave(spec: &Value) -> Result<(), Vec<FieldError>> {
    let o = object(spec, "wave spec")?;
    let has_signal = o.get("signal").is_some_and(|v| match v {
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
        _ => false,
    });
    let has_reg = o
        .get("reg")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let mut errors = Vec::new();
    if !has_signal && !has_reg {
        errors.push(err(
            "signal",
            "requires non-empty \"signal\" (timing) or \"reg\" (bitfield)",
        ));
        return Err(errors);
    }
    if let Some(signals) = o.get("signal").and_then(Value::as_array) {
        for (i, signal) in signals.iter().enumerate() {
            if let Some(wave) = signal
                .as_str()
                .or_else(|| signal.get("wave").and_then(Value::as_str))
            {
                if let Some((at, c)) = wave.char_indices().find(|(_, c)| !WAVE_CHARS.contains(*c)) {
                    errors.push(err(
                        format!("signal[{i}].wave"),
                        format!("invalid character {c:?} at index {at}"),
                    ));
                }
                let ticks = wave.chars().filter(|c| "pPnN".contains(*c)).count();
                if ticks > 2 && wave.contains('.') && wave.chars().all(|c| "pPnN.".contains(c)) {
                    let every = wave.chars().count();
                    errors.push(err(
                        format!("signal[{i}].wave"),
                        format!(
                            "this clock ticks {every} times, once per character, not {ticks} times: write {ticks} characters and \"period\": {}",
                            every.div_ceil(ticks)
                        ),
                    ));
                }
            } else if signal.is_object() {
                // An empty spacer object is valid; other objects must carry a wave.
                if !signal.as_object().is_some_and(Map::is_empty) {
                    errors.push(err(format!("signal[{i}]"), "invalid signal object"));
                }
            } else {
                errors.push(err(
                    format!("signal[{i}]"),
                    "must be a signal object {} or group array [...]",
                ));
            }
        }
    }
    if let Some(regs) = o.get("reg").and_then(Value::as_array) {
        for (i, reg) in regs.iter().enumerate() {
            if let Some(bits) = reg.get("bits").and_then(Value::as_i64)
                && bits <= 0
            {
                errors.push(err(
                    format!("reg[{i}].bits"),
                    format!("must be > 0 (got {bits})"),
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn validate_tier_b(engine: &str, spec: &Value) -> Result<(), Vec<FieldError>> {
    match engine.trim().to_ascii_lowercase().as_str() {
        "chem" => chem(spec),
        "chart" => chart(spec),
        "geo" => geo(spec),
        "wave" => wave(spec),
        other => Err(vec![err(
            "engine",
            format!("unknown Tier B engine {other:?}"),
        )]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_clock_that_repeats_its_ticks_is_refused_with_the_right_form() {
        let clock = |w: &str| wave(&serde_json::json!({"signal": [{"name": "CLK", "wave": w}]}));
        assert!(clock("p.....").is_ok());
        let errors = clock("p..p..p..").unwrap_err();
        assert!(errors[0].message.contains("\"period\": 3"), "{errors:?}");
    }

    #[test]
    fn validators_report_fields() {
        assert!(validate_tier_b("chem", &json!({"smiles": "CCO"})).is_ok());
        let errors = validate_tier_b("chem", &json!({"smiles": "C C"})).unwrap_err();
        assert_eq!(errors[0].field, "smiles");
    }
}
