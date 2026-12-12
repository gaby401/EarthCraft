use super::App;
use earthcraft_core::{camera::Cam, genesis::World};
use serde::{Serialize, Deserialize};
use std::{fs, io::{self, Write}, path::PathBuf, time::Instant};

#[derive(Serialize)]
struct SaveRef<'a> {
    schema_version: u32,
    world: &'a World,
    camera: [f64; 4],
    speed: u32,
}
fn default_speed() -> u32 { 1 }
#[derive(Deserialize)]
struct Save {
    schema_version: u32,
    world: World,
    camera: [f64; 4],
    #[serde(default = "default_speed")]
    speed: u32,
}
fn path() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No private data directory"))?;
    if !base.is_absolute() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Data directory must be absolute")); }
    Ok(base.join("genesis").join("genesis-world.json"))
}
impl App {
    pub(super) fn save_genesis(&self) -> Result<(), Box<dyn std::error::Error>> {
        let path = path()?;
        fs::create_dir_all(path.parent().ok_or("Missing save directory")?)?;
        let temp = path.with_extension("json.tmp");
        let data = serde_json::to_vec(&SaveRef {
            schema_version: 1, world: &self.genesis,
            camera: [self.cam.lat, self.cam.lon, self.cam.heading, self.cam.alt],
            speed: self.genesis_speed,
        })?;
        let mut file = fs::File::create(&temp)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(temp, path)?;
        Ok(())
    }
    pub(super) fn load_genesis(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        fs::File::open(path()?)?.take(8_000_001).read_to_end(&mut bytes)?;
        if bytes.len() > 8_000_000 { return Err("Save exceeds size limit".into()); }
        let save: Save = serde_json::from_slice(&bytes)?;
        let [lat, lon, heading, alt] = save.camera;
        if save.schema_version != 1 || !save.world.valid() ||
            !save.camera.iter().all(|v| v.is_finite()) ||
            lat.abs() > earthcraft_core::MAX_CAMERA_LATITUDE_DEG || lon.abs() > 180.0 ||
            !(earthcraft_core::MIN_CAMERA_ALTITUDE_KM..=earthcraft_core::MAX_CAMERA_ALTITUDE_KM).contains(&alt) ||
            !(1..=100).contains(&save.speed) {
            return Err("Unsupported or invalid world save".into());
        }
        self.genesis = save.world;
        self.cam = Cam { lat, lon, heading, alt };
        self.fly = None;
        self.genesis_running = false;
        self.genesis_spawn = false;
        self.genesis_impact = false;
        self.genesis_flash = None;
        self.genesis_speed = save.speed;
        self.genesis_last_tick = Instant::now();
        Ok(())
    }
}
