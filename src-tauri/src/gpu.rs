//! Sample GPU 0 only when requested by Monitor. No driver requirement at startup.
use nvml_wrapper::{Nvml, enum_wrappers::device::TemperatureSensor};
use serde::Serialize;
use std::sync::Mutex;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuStats {
    name: String,
    utilization: Option<f64>,
    vram_used_mib: Option<f64>,
    vram_total_mib: Option<f64>,
    temperature_c: Option<f64>,
    power_w: Option<f64>,
}

#[cfg(target_os = "linux")]
fn load() -> Option<Nvml> {
    Nvml::init().ok()
}

#[cfg(not(target_os = "linux"))]
fn load() -> Option<Nvml> {
    // Use explicit driver locations instead of searching the working directory.
    let system =
        std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/nvml.dll");
    let legacy = std::env::var_os("ProgramFiles")
        .map(|dir| std::path::PathBuf::from(dir).join("NVIDIA Corporation/NVSMI/nvml.dll"));
    std::iter::once(system)
        .chain(legacy)
        .filter(|path| path.is_absolute() && path.is_file())
        .find_map(|path| Nvml::builder().lib_path(path.as_os_str()).init().ok())
}

fn sample(nvml: &Nvml) -> Option<GpuStats> {
    let device = nvml.device_by_index(0).ok()?;
    let memory = device.memory_info().ok();
    Some(GpuStats {
        name: device.name().unwrap_or_else(|_| "NVIDIA GPU 0".into()),
        utilization: device
            .utilization_rates()
            .ok()
            .map(|rates| rates.gpu as f64),
        vram_used_mib: memory.as_ref().map(|m| m.used as f64 / 1_048_576.0),
        vram_total_mib: memory.map(|m| m.total as f64 / 1_048_576.0),
        temperature_c: device
            .temperature(TemperatureSensor::Gpu)
            .ok()
            .map(f64::from),
        power_w: device.power_usage().ok().map(|mw| mw as f64 / 1000.0),
    })
}

pub async fn query() -> Option<GpuStats> {
    // A driver call may outlive the timeout. Skip overlapping work on tab changes.
    static DRIVER: Mutex<Option<Nvml>> = Mutex::new(None);
    let task = tokio::task::spawn_blocking(|| {
        let mut driver = DRIVER.try_lock().ok()?;
        if driver.is_none() {
            *driver = load();
        }
        let stats = sample(driver.as_ref()?);
        if stats.is_none() {
            *driver = None;
        }
        stats
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .ok()?
        .ok()?
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "requires an NVIDIA driver and GPU"]
    fn live_nvml() {
        let driver = super::load().expect("NVML");
        let stats = super::sample(&driver).expect("GPU 0");
        println!("{stats:?}");
        assert!(stats.vram_total_mib.unwrap() > 0.0);
        assert!(stats.vram_used_mib.unwrap() <= stats.vram_total_mib.unwrap());
        assert!(stats.utilization.is_none_or(|v| (0.0..=100.0).contains(&v)));
    }
}
