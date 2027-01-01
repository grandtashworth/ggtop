//! Temperatures, fans, power and batteries.

use crate::proc::sysfs;
use crate::text::clean;
use std::time::Instant;

pub struct Heat {
    pub name: String,
    pub now: f64,
    /// Where it gets dangerous.
    pub limit: f64,
    /// One of several in the same part, such as a single core.
    pub detail: bool,
    file: String,
}

pub struct Battery {
    pub name: String,
    pub level: Option<f64>,
    pub state: String,
    /// The computer's own, and not that of a mouse.
    pub own: bool,
}

#[derive(Default)]
pub struct Sensors {
    pub heat: Vec<Heat>,
    pub fans: Vec<(String, f64)>,
    pub batteries: Vec<Battery>,
    /// What the processor takes, in watts.
    pub power: Option<f64>,
    fan_files: Vec<(String, String)>,
    energy: Option<(f64, Instant)>,
    found: bool,
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| clean(t.trim()))
}

fn number(path: &str) -> Option<f64> {
    read(path)?.parse().ok()
}

fn folders(path: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(sysfs(path))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

impl Sensors {
    fn find(&mut self) {
        self.found = true;
        for d in folders("class/hwmon") {
            let chip = read(&format!("{d}/name")).unwrap_or_default();
            let part = match chip.as_str() {
                "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" => "Processor".to_string(),
                "nvme" | "drivetemp" => read(&format!("{d}/device/model")).unwrap_or("Disk".into()),
                "amdgpu" | "nouveau" | "i915" | "xe" => "Graphics".into(),
                "acpitz" => "Board".into(),
                c if c.starts_with("pch") => "Chipset".into(),
                c if c.starts_with("iwlwifi") || c.starts_with("mt7") || c.starts_with("ath") => "Wi-Fi card".into(),
                c => c.into(),
            };
            let mut several = false;
            for i in 1..=40 {
                let file = format!("{d}/temp{i}_input");
                if let Some(t) = number(&file) {
                    let label = read(&format!("{d}/temp{i}_label")).unwrap_or_default();
                    let limit = number(&format!("{d}/temp{i}_crit")).map_or(100.0, |l| l / 1e3);
                    self.heat.push(Heat {
                        name: if several {
                            format!("{part}, {}", if label.is_empty() { i.to_string() } else { label })
                        } else {
                            part.clone()
                        },
                        now: t / 1e3,
                        // Some say 0 or 65,000 where they mean "none".
                        limit: if (40.0..150.0).contains(&limit) { limit } else { 100.0 },
                        detail: several,
                        file,
                    });
                    several = true;
                }
                let fan = format!("{d}/fan{i}_input");
                if i <= 12 && number(&fan).is_some() {
                    let label = read(&format!("{d}/fan{i}_label"));
                    self.fan_files.push((label.unwrap_or_else(|| format!("{part} fan {i}")), fan));
                }
            }
        }
    }

    pub fn look(&mut self) {
        if !self.found {
            self.find();
        }
        for h in &mut self.heat {
            h.now = number(&h.file).map_or(h.now, |v| v / 1e3);
        }
        self.fans = self.fan_files.iter().filter_map(|(n, f)| Some((n.clone(), number(f)?))).collect();
        // Linux keeps this from ordinary users.
        let now = Instant::now();
        let used = number(&sysfs("class/powercap/intel-rapl:0/energy_uj"));
        self.power = match (used, self.energy) {
            (Some(u), Some((was, then))) if u >= was && now > then => {
                Some((u - was) / 1e6 / (now - then).as_secs_f64())
            }
            (Some(_), _) => self.power,
            _ => None,
        };
        self.energy = used.map(|u| (u, now));
        self.batteries = folders("class/power_supply")
            .into_iter()
            .filter(|d| read(&format!("{d}/type")).as_deref() == Some("Battery"))
            .map(|d| {
                let own = read(&format!("{d}/scope")).as_deref() != Some("Device");
                Battery {
                    name: read(&format!("{d}/model_name"))
                        .filter(|n| !n.is_empty() && !own)
                        .unwrap_or("Battery".into()),
                    level: number(&format!("{d}/capacity")).map(|c| c / 100.0),
                    state: match read(&format!("{d}/capacity_level")) {
                        Some(l) if number(&format!("{d}/capacity")).is_none() => l.to_lowercase(),
                        _ => read(&format!("{d}/status")).unwrap_or_default().to_lowercase(),
                    },
                    own,
                }
            })
            .collect();
    }

    pub fn hottest(&self) -> Option<&Heat> {
        self.heat.iter().max_by(|a, b| (a.now / a.limit).total_cmp(&(b.now / b.limit)))
    }
}
