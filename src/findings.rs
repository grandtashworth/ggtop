//! What a person who knows computers would point at first.

use crate::gpu::Gpus;
use crate::system::System;
use crate::table::Table;
use crate::text::{bytes, many, rate};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Bad,
    Watch,
}

#[derive(Clone, PartialEq, Debug)]
pub enum About {
    Cpu,
    Memory,
    Disk,
    Net,
    Gpu,
    Program(String),
}

pub struct Finding {
    pub level: Level,
    pub text: String,
    pub about: About,
}

pub fn findings(s: &System, t: &Table, g: &Gpus) -> Vec<Finding> {
    let mut out = vec![];
    let mut say = |level, text: String, about| out.push(Finding { level, text, about });
    let cores = s.cores.len().max(1) as f64;
    let busiest = t.programs.iter().max_by(|a, b| a.steady.total_cmp(&b.steady));
    let largest = t.programs.iter().max_by_key(|p| p.memory);
    let [_, memory, disk] = s.pressure.map(Option::unwrap_or_default);
    let m = &s.memory;
    let holder = largest.map_or(String::new(), |p| format!(" {} holds the most: {}.", p.name, bytes(p.memory)));

    if memory.some > 0.10 {
        let share = memory.some * 100.0;
        say(
            Level::Bad,
            format!("Memory is short: programs wait for it {share:.0}% of the time.{holder}"),
            About::Memory,
        );
    } else if m.total > 0 && m.share() > 0.95 {
        say(Level::Bad, format!("Memory is nearly full: {} left.{holder}", bytes(m.available)), About::Memory);
    } else if s.swap_in > 2e6 {
        let speed = rate(s.swap_in);
        say(Level::Watch, format!("Memory comes back from swap at {speed}, which is slow.{holder}"), About::Memory);
    }
    if s.killed_for_memory > 0 {
        let n = many(s.killed_for_memory as usize, "program", "programs");
        say(Level::Bad, format!("Out of memory: Linux ended {n} since ggtop started."), About::Memory);
    }

    let full = s.cpu_line.recent(3);
    if let Some(p) = busiest {
        let about = About::Program(p.name.clone());
        if full > 0.90 {
            let text = format!("The processor is full. {} uses {:.1} of {cores} cores.", p.name, p.steady);
            say(Level::Bad, text, about);
        } else if full > 0.70 {
            let text = format!("The processor is busy. {} uses {:.1} of {cores} cores.", p.name, p.steady);
            say(Level::Watch, text, about);
        } else if p.steady > 0.95 && cores > 1.0 {
            say(Level::Watch, format!("{} keeps {:.1} of {cores} cores busy.", p.name, p.steady), about);
        }
    }
    if s.all.stolen > 0.10 {
        let share = s.all.stolen * 100.0;
        say(Level::Watch, format!("The host gives {share:.0}% of this machine's time to others."), About::Cpu);
    }
    if s.heat.is_some_and(|h| h >= 90.0) {
        say(Level::Watch, format!("The processor is hot: {:.0}°C.", s.heat.unwrap_or(0.0)), About::Cpu);
    }

    let worst = s.disks.iter().filter(|d| d.is_real()).max_by(|a, b| a.busy.total_cmp(&b.busy));
    if let Some(d) = worst.filter(|_| disk.some > 0.25) {
        let (share, name) = (disk.some * 100.0, &d.name);
        let text = format!("Programs wait for a disk {share:.0}% of the time. {name} is {:.0}% busy.", d.busy * 100.0);
        say(if disk.all > 0.25 { Level::Bad } else { Level::Watch }, text, About::Disk);
    }
    for f in s.spaces.iter().filter(|f| f.full() > 0.90) {
        let level = if f.full() > 0.97 { Level::Bad } else { Level::Watch };
        let text = format!("The disk at {} is {:.0}% full: {} left.", f.path, f.full() * 100.0, bytes(f.left));
        say(level, text, About::Disk);
    }
    for c in s.cards.iter().filter(|c| c.is_real() && c.errors > 1.0) {
        say(Level::Watch, format!("{} has {:.0} errors a second.", c.name, c.errors), About::Net);
    }
    if let Some((name, d)) = s.signal.as_ref().filter(|s| s.1 < -80.0) {
        say(Level::Watch, format!("The Wi-Fi signal is very weak on {name}: {d:.0} dBm."), About::Net);
    }
    if s.resent > 0.05 {
        let share = s.resent * 100.0;
        say(Level::Watch, format!("The network loses data: {share:.0}% had to be sent again."), About::Net);
    }
    for m in &s.broken_sets {
        say(Level::Bad, format!("The RAID set {m} is missing a disk."), About::Disk);
    }
    if s.slowed > 0.0 {
        say(Level::Watch, "The processor slows itself down to stay cool.".into(), About::Cpu);
    }
    for g in &g.all {
        let heat = g.heat.map_or(String::new(), |h| format!(" ({h:.0}°C)"));
        if g.slowed == "to stay cool" {
            say(Level::Watch, format!("The {} is hot{heat} and slows itself down.", g.name), About::Gpu);
        } else if g.heat.is_some_and(|h| h >= 92.0) {
            say(Level::Watch, format!("The {} is hot{heat}.", g.name), About::Gpu);
        }
        if g.total > 0 && g.memory_share() > 0.95 {
            say(Level::Watch, format!("The memory of the {} is full: {}.", g.name, bytes(g.used)), About::Gpu);
        }
    }
    let stuck = t.all.values().filter(|p| p.state == b'Z').count();
    if stuck > 20 {
        say(Level::Watch, format!("{stuck} ended processes were never collected by their parent."), About::Cpu);
    }
    out.sort_by_key(|f| f.level);
    out
}

/// When there is nothing to point at.
pub fn calm(s: &System) -> String {
    let free = 100.0 - s.cpu_line.recent(3) * 100.0;
    format!("All calm. {free:.0}% of the processor and {} of memory are free.", bytes(s.memory.available))
}
