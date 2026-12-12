//! Region-based sandbox prototype; no rendering dependencies.
#[derive(Debug, Clone, PartialEq)]
pub struct Settlement {
    pub latitude: f64,
    pub longitude: f64,
    pub population: u64,
}
#[derive(Debug, Default)]
pub struct World {
    pub year: u64,
    pub settlements: Vec<Settlement>,
}
impl World {
    pub fn spawn(&mut self, latitude: f64, longitude: f64, population: u64) -> bool {
        if !latitude.is_finite() || !longitude.is_finite() || latitude.abs() > 90.0 || longitude.abs() > 180.0 || population == 0 { return false; }
        self.settlements.push(Settlement { latitude, longitude, population });
        true
    }
    pub fn tick(&mut self) {
        self.year = self.year.saturating_add(1);
        for s in &mut self.settlements {
            if s.population > 0 {
                let growth = (s.population / 50).max(1);
                s.population = s.population.saturating_add(growth).min(1_000_000);
            }
        }
    }
    pub fn population(&self) -> u64 {
        self.settlements.iter().fold(0u64, |total, s| total.saturating_add(s.population))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spawn_and_grow() {
        let mut w = World::default();
        assert!(w.spawn(32.0, 35.0, 100));
        w.tick();
        assert_eq!(w.population(), 102);
        assert_eq!(w.year, 1);
    }
    #[test]
    fn reject_invalid_coordinates() {
        let mut w = World::default();
        assert!(!w.spawn(f64::NAN, 0.0, 100));
        assert!(!w.spawn(91.0, 0.0, 100));
        assert_eq!(w.population(), 0);
    }
}
