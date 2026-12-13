//! Region-based sandbox prototype; no rendering dependencies.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settlement {
    pub latitude: f64,
    pub longitude: f64,
    pub population: u64,
    #[serde(default)]
    pub founded_at: u64,
    #[serde(default = "initial_food")]
    pub food: u64,
    #[serde(default)]
    pub wood: u64,
    #[serde(default)]
    pub buildings: u32,
}
fn initial_food() -> u64 { 500 }
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct World {
    pub year: u64,
    pub settlements: Vec<Settlement>,
}
impl World {
    pub fn spawn(&mut self, latitude: f64, longitude: f64, population: u64) -> bool {
        if !latitude.is_finite() || !longitude.is_finite() || latitude.abs() > 90.0 || longitude.abs() > 180.0 || population == 0 || population > 1_000_000 || self.settlements.len() >= 10_000 { return false; }
        self.settlements.push(Settlement { latitude, longitude, population, founded_at: self.year, food: initial_food(), wood: 0, buildings: 0 });
        true
    }
    pub fn tick(&mut self) {
        self.year = self.year.saturating_add(1);
        for s in &mut self.settlements {
            if s.population > 0 {
                let harvest = s.population.saturating_mul(2).min(300 + u64::from(s.buildings) * 200);
                s.food = s.food.saturating_add(harvest).min(10_000_000);
                s.wood = s.wood.saturating_add((s.population / 5).max(1)).min(10_000_000);
                if s.wood >= 50 && s.buildings < 1000 && u64::from(s.buildings) < s.population.div_ceil(20) {
                    s.wood -= 50;
                    s.buildings += 1;
                }
                if s.food >= s.population {
                    s.food -= s.population;
                    let growth = (s.population / 50).max(1);
                    s.population = s.population.saturating_add(growth).min(1_000_000);
                } else {
                    s.population = s.population.saturating_sub((s.population / 20).max(1));
                    s.food = 0;
                }
            }
        }
        self.settlements.retain(|s| s.population > 0);
    }
    /// Simplified impact: reduce population within a spherical radius.
    pub fn impact(&mut self, lat: f64, lon: f64, radius_km: f64) -> u64 {
        if !lat.is_finite() || !lon.is_finite() || lat.abs() > 90.0 || lon.abs() > 180.0 || !radius_km.is_finite() || radius_km <= 0.0 { return 0; }
        let mut lost = 0u64;
        for s in &mut self.settlements {
            let a = ((s.latitude - lat).to_radians() / 2.0).sin().powi(2)
                + lat.to_radians().cos() * s.latitude.to_radians().cos()
                * ((s.longitude - lon).to_radians() / 2.0).sin().powi(2);
            let distance = 2.0 * crate::EARTH_RADIUS_KM * a.clamp(0.0, 1.0).sqrt().asin();
            if distance < radius_km {
                let casualties = (s.population as f64 * (1.0 - distance / radius_km)).round() as u64;
                s.population = s.population.saturating_sub(casualties);
                lost = lost.saturating_add(casualties);
            }
        }
        self.settlements.retain(|s| s.population > 0);
        lost
    }
    pub fn valid(&self) -> bool {
        self.settlements.len() <= 10_000 && self.settlements.iter().all(|s|
            s.latitude.is_finite() && s.latitude.abs() <= 90.0 &&
            s.longitude.is_finite() && s.longitude.abs() <= 180.0 &&
            (1..=1_000_000).contains(&s.population) && s.founded_at <= self.year && s.food <= 10_000_000 && s.wood <= 10_000_000 && s.buildings <= 1000)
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
    fn villages_collect_resources_and_build() {
        let mut w = World::default();
        assert!(w.spawn(10.0, 10.0, 100));
        for _ in 0..10 { w.tick(); }
        assert!(w.settlements[0].buildings > 0);
        assert!(w.settlements[0].food > 0);
        assert!(w.valid());
    }
    #[test]
    fn impact_is_local() {
        let mut w = World::default();
        w.spawn(0.0, 179.9, 100);
        w.spawn(0.0, 0.0, 100);
        assert!(w.impact(0.0, -179.9, 100.0) > 0);
        assert_eq!(w.settlements[1].population, 100);
    }
    #[test]
    fn repeated_impacts_and_cleanup() {
        let mut w = World::default();
        w.spawn(0.0, 0.0, 100);
        assert_eq!(w.impact(0.0, 0.0, 500.0), 100);
        assert_eq!(w.impact(0.0, 0.0, 500.0), 0);
        assert!(w.settlements.is_empty());
        assert!(w.valid());
    }
    #[test]
    fn json_roundtrip() {
        let mut w = World::default();
        w.tick();
        w.spawn(1.0, 2.0, 100);
        let restored: World = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        assert_eq!(restored.year, w.year);
        assert_eq!(restored.settlements, w.settlements);
        assert!(restored.valid());
    }
    #[test]
    fn reject_invalid_coordinates() {
        let mut w = World::default();
        assert!(!w.spawn(f64::NAN, 0.0, 100));
        assert!(!w.spawn(91.0, 0.0, 100));
        assert_eq!(w.population(), 0);
    }
}
