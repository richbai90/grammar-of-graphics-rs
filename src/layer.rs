use std::sync::Arc;

use crate::data::Data;
use crate::geom::Geom;
use crate::mapping::Mapping;
use crate::position::PositionKind;
use crate::stat::{StatKind, StatParams};

/// One layer: data + mapping + geom + stat + position (paper §3).
/// A layer may omit data/mapping/stat — the plot defaults fill them in
/// (paper §4's hierarchy of defaults is resolved by `build.rs`).
#[derive(Debug, Clone)]
pub struct Layer {
    /// Per-layer data override; None uses the plot default dataset.
    pub data: Option<Arc<Data>>,
    /// Layer mappings overriding plot defaults per aesthetic.
    pub mapping: Mapping,
    pub geom: Geom,
    /// Explicit stat; the geom default is resolved at build time when None.
    pub stat: Option<StatKind>,
    /// Explicit position; defaults to identity.
    pub position: PositionKind,
    pub stat_params: StatParams,
}

impl Layer {
    pub fn new(geom: Geom) -> Self {
        Layer {
            data: None,
            mapping: Mapping::new(),
            geom,
            stat: None,
            position: PositionKind::Identity,
            stat_params: StatParams::default(),
        }
    }

    pub fn with_data(mut self, data: Arc<Data>) -> Self {
        self.data = Some(data);
        self
    }

    pub fn with_mapping(mut self, mapping: Mapping) -> Self {
        self.mapping = mapping;
        self
    }

    pub fn with_stat(mut self, stat: StatKind) -> Self {
        self.stat = Some(stat);
        self
    }

    pub fn with_position(mut self, position: PositionKind) -> Self {
        self.position = position;
        self
    }

    /// Effective stat: explicit override or the geom's default.
    pub fn effective_stat(&self) -> StatKind {
        self.stat.unwrap_or_else(|| self.geom.kind.default_stat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::GeomKind;

    #[test]
    fn stat_defaults_from_geom() {
        let l = Layer::new(Geom::new(GeomKind::Histogram));
        assert_eq!(l.effective_stat(), StatKind::Bin);
        let l = l.with_stat(StatKind::Identity);
        assert_eq!(l.effective_stat(), StatKind::Identity);
    }
}
