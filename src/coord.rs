/// Coordinate systems (paper §3.3). Unlike scales, coords transform all
/// position variables simultaneously and reshape geometric objects — the
/// coord transform is the LAST step before drawing (paper §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Coord {
    #[default]
    Cartesian,
    /// Polar coordinates (paper §6.2): pie (theta = y), bullseye (theta = x)
    /// and Coxcomb (bar chart in polar) charts.
    Polar {
        /// Which aesthetic maps to the angle.
        theta: ThetaAxis,
        /// Starting angle in degrees (0 = east by default).
        start: f64,
        /// +1 counterclockwise, -1 clockwise.
        direction: f64,
        /// Minimum radius, avoids compression near the origin.
        r_min: f64,
    },
    /// Log coordinate transform, applied at draw time (paper §6.3: a
    /// straight line becomes a curve).
    SemiLog { log_x: bool, log_y: bool, base: f64 },
}

/// Which position aesthetic maps to the polar angle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThetaAxis {
    #[default]
    X,
    Y,
}

impl Coord {
    pub fn cartesian() -> Coord {
        Coord::Cartesian
    }

    /// Pie chart coord: bar height (y) mapped to angle (paper §6.2).
    pub fn polar_y() -> Coord {
        Coord::Polar {
            theta: ThetaAxis::Y,
            start: 0.0,
            direction: 1.0,
            r_min: 0.0,
        }
    }

    /// Bullseye coord: angle mapped to the x-axis (paper §6.2).
    pub fn polar_x() -> Coord {
        Coord::Polar {
            theta: ThetaAxis::X,
            start: 0.0,
            direction: 1.0,
            r_min: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polar_defaults() {
        let c = Coord::polar_y();
        assert!(matches!(
            c,
            Coord::Polar {
                theta: ThetaAxis::Y,
                ..
            }
        ));
        let c = Coord::polar_x();
        assert!(matches!(
            c,
            Coord::Polar {
                theta: ThetaAxis::X,
                ..
            }
        ));
    }
}
