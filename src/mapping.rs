use std::fmt;

/// Value used in constant aesthetic mappings, scale limits, breaks and labels.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Num(f64),
    Str(String),
    Bool(bool),
    None,
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn is_none(&self) -> bool {
        matches!(self, Value::None)
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Num(n) => write!(f, "{n}"),
            Value::Str(s) => write!(f, "{s}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::None => write!(f, "NA"),
        }
    }
}

/// Perceivable attributes a variable can be mapped to (paper §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Aesthetic {
    X,
    Y,
    Color,
    Fill,
    Shape,
    Size,
    Alpha,
    Linetype,
    Weight,
    Label,
    Group,
    /// Image source (a file path) drawn by the image geom. Pass-through:
    /// it carries no scale and is never trained.
    Image,
}

impl Aesthetic {
    /// Canonical display name, used in errors and legend titles.
    pub fn name(self) -> &'static str {
        match self {
            Aesthetic::X => "x",
            Aesthetic::Y => "y",
            Aesthetic::Color => "color",
            Aesthetic::Fill => "fill",
            Aesthetic::Shape => "shape",
            Aesthetic::Size => "size",
            Aesthetic::Alpha => "alpha",
            Aesthetic::Linetype => "linetype",
            Aesthetic::Weight => "weight",
            Aesthetic::Label => "label",
            Aesthetic::Group => "group",
            Aesthetic::Image => "image",
        }
    }

    pub fn parse(name: &str) -> Option<Aesthetic> {
        Some(match name {
            "x" => Aesthetic::X,
            "y" => Aesthetic::Y,
            "color" | "colour" => Aesthetic::Color,
            "fill" => Aesthetic::Fill,
            "shape" => Aesthetic::Shape,
            "size" => Aesthetic::Size,
            "alpha" => Aesthetic::Alpha,
            "linetype" => Aesthetic::Linetype,
            "weight" => Aesthetic::Weight,
            "label" => Aesthetic::Label,
            "group" => Aesthetic::Group,
            "image" => Aesthetic::Image,
            _ => return None,
        })
    }

    /// Position aesthetics drive the coordinate system.
    pub fn is_position(self) -> bool {
        matches!(self, Aesthetic::X | Aesthetic::Y)
    }
}

impl fmt::Display for Aesthetic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Where an aesthetic value comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum AesSpec {
    /// A column of the (possibly stat-transformed) data.
    Var(String),
    /// A variable computed by the stat, written `..name..` (paper §6.1).
    AfterStat(String),
    /// A constant value, not dependent on data rows.
    Const(Value),
}

impl AesSpec {
    /// Parse a mapping value: `..count..` (or `after_stat("count")`) becomes
    /// an after-stat reference; everything else is a column name or constant.
    pub fn parse(text: &str) -> AesSpec {
        let trimmed = text.trim();
        if trimmed.starts_with("..") && trimmed.ends_with("..") && trimmed.len() > 4 {
            return AesSpec::AfterStat(trimmed[2..trimmed.len() - 2].to_string());
        }
        // An empty string is a constant (aes(x="") for pie charts).
        if trimmed.is_empty() {
            return AesSpec::Const(Value::Str(String::new()));
        }
        AesSpec::Var(trimmed.to_string())
    }

    /// The underlying variable name (for column lookup and error messages).
    pub fn variable(&self) -> &str {
        match self {
            AesSpec::Var(v) | AesSpec::AfterStat(v) => v.as_str(),
            AesSpec::Const(_) => "",
        }
    }

    pub fn is_after_stat(&self) -> bool {
        matches!(self, AesSpec::AfterStat(..))
    }
}

/// Aesthetic mappings for a plot or a layer: ordered aesthetic → spec pairs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mapping {
    entries: Vec<(Aesthetic, AesSpec)>,
}

impl Mapping {
    pub fn new() -> Self {
        Mapping::default()
    }

    /// Positional/keyword constructor used by the Python `aes()` helper.
    pub fn from_pairs(pairs: Vec<(Aesthetic, AesSpec)>) -> Self {
        let mut m = Mapping::new();
        for (aes, spec) in pairs {
            m.set(aes, spec);
        }
        m
    }

    pub fn set(&mut self, aes: Aesthetic, spec: impl Into<AesSpec>) {
        let spec = spec.into();
        if let Some(slot) = self.entries.iter_mut().find(|(a, _)| *a == aes) {
            slot.1 = spec;
        } else {
            self.entries.push((aes, spec));
        }
    }

    pub fn get(&self, aes: Aesthetic) -> Option<&AesSpec> {
        self.entries.iter().find(|(a, _)| *a == aes).map(|(_, s)| s)
    }

    /// Iteration in insertion order (x, y typically first).
    pub fn iter(&self) -> impl Iterator<Item = (Aesthetic, &AesSpec)> {
        self.entries.iter().map(|(a, s)| (*a, s))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Aesthetics used, in insertion order.
    pub fn used(&self) -> Vec<Aesthetic> {
        self.entries.iter().map(|(a, _)| *a).collect()
    }

    /// Layer mappings override plot defaults per aesthetic (paper §4).
    pub fn merge(plot_default: &Mapping, layer: &Mapping) -> Mapping {
        let mut entries = plot_default.entries.clone();
        for (aes, spec) in &layer.entries {
            if let Some(slot) = entries.iter_mut().find(|(a, _)| a == aes) {
                slot.1 = spec.clone();
            } else {
                entries.push((*aes, spec.clone()));
            }
        }
        Mapping { entries }
    }

    /// All variable references (both plain and after-stat) in this mapping.
    pub fn variables(&self) -> Vec<&str> {
        self.entries
            .iter()
            .filter_map(|(_, s)| match s {
                AesSpec::Var(v) | AesSpec::AfterStat(v) => Some(v.as_str()),
                AesSpec::Const(_) => None,
            })
            .collect()
    }
}

impl From<String> for AesSpec {
    fn from(s: String) -> Self {
        AesSpec::parse(&s)
    }
}

impl From<&str> for AesSpec {
    fn from(s: &str) -> Self {
        AesSpec::parse(s)
    }
}

impl From<Value> for AesSpec {
    fn from(v: Value) -> Self {
        AesSpec::Const(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_names_roundtrip() {
        for aes in [
            Aesthetic::X,
            Aesthetic::Y,
            Aesthetic::Color,
            Aesthetic::Fill,
            Aesthetic::Shape,
            Aesthetic::Size,
            Aesthetic::Alpha,
            Aesthetic::Linetype,
            Aesthetic::Weight,
            Aesthetic::Label,
            Aesthetic::Group,
            Aesthetic::Image,
        ] {
            assert_eq!(Aesthetic::parse(aes.name()), Some(aes));
            assert_eq!(
                Aesthetic::parse(aes.name()).unwrap().to_string(),
                aes.to_string()
            );
        }
        assert_eq!(Aesthetic::parse("colour"), Some(Aesthetic::Color));
        assert_eq!(Aesthetic::parse("bogus"), None);
    }

    #[test]
    fn layer_overrides_plot_default_per_aesthetic() {
        let mut plot = Mapping::new();
        plot.set(Aesthetic::X, "carat");
        plot.set(Aesthetic::Y, "price");
        plot.set(Aesthetic::Color, Value::Str("steelblue".into()));

        let mut layer = Mapping::new();
        layer.set(Aesthetic::Y, "depth");
        layer.set(Aesthetic::Label, "city");

        let merged = Mapping::merge(&plot, &layer);
        assert_eq!(
            merged.get(Aesthetic::X),
            Some(&AesSpec::Var("carat".into()))
        );
        assert_eq!(
            merged.get(Aesthetic::Y),
            Some(&AesSpec::Var("depth".into()))
        );
        assert_eq!(
            merged.get(Aesthetic::Color),
            Some(&AesSpec::Const(Value::Str("steelblue".into())))
        );
        assert_eq!(
            merged.get(Aesthetic::Label),
            Some(&AesSpec::Var("city".into()))
        );
    }

    #[test]
    fn after_stat_parsing() {
        assert_eq!(
            AesSpec::parse("..count.."),
            AesSpec::AfterStat("count".into())
        );
        assert_eq!(
            AesSpec::parse("..density.."),
            AesSpec::AfterStat("density".into())
        );
        assert_eq!(AesSpec::parse("count"), AesSpec::Var("count".into()));
        assert_eq!(AesSpec::parse(".."), AesSpec::Var("..".into()));
        assert!(AesSpec::parse("..count..").is_after_stat());
    }

    #[test]
    fn mapping_set_replaces_keeps_order() {
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "a");
        m.set(Aesthetic::Y, "b");
        m.set(Aesthetic::X, "c");
        let used: Vec<Aesthetic> = m.used();
        assert_eq!(used, vec![Aesthetic::X, Aesthetic::Y]);
        assert_eq!(m.get(Aesthetic::X), Some(&AesSpec::Var("c".into())));
    }

    #[test]
    fn variables_list_includes_after_stat() {
        let mut m = Mapping::new();
        m.set(Aesthetic::X, "price");
        m.set(Aesthetic::Y, "..count..");
        assert_eq!(m.variables(), vec!["price", "count"]);
    }
}
