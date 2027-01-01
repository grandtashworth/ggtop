//! The pages of the graphics cards and of the sensors.

use super::*;

impl App {
    pub(super) fn draw_gpu(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let mut y = a.y;
        page.order.clear();
        if self.gpus.all.is_empty() {
            c.put(a.x, y, a.w, "No graphics card was found.", Ink::Dim, false);
            return;
        }
        let tall = (a.h / 6).clamp(1, 5);
        for g in &self.gpus.all {
            if y + 4 > a.y + a.h {
                break;
            }
            let busy = g.busy.map_or("measuring".into(), |b| format!("{} busy", part(b)));
            let busy = if g.asleep { "asleep, to save power".into() } else { busy };
            let n = c.put(a.x, y, a.w, &g.name, Ink::Text, true);
            c.put(a.x + n + 3, y, a.w.saturating_sub(n + 3), &busy, Ink::Accent, true);
            y += 1;
            let of = |v: Option<f64>, u: &str| v.map(|v| format!("{v:.0}{u}"));
            let power = of(g.power, "").map(|p| g.limit.map_or(format!("{p} W"), |l| format!("{p} of {l:.0} W")));
            let memory = (g.total > 0)
                .then(|| format!("memory {} of {} ({})", bytes(g.used), bytes(g.total), part(g.memory_share())));
            let one = [memory, of(g.heat, "°C"), g.fan.as_ref().map(|f| format!("fan {f}")), power];
            let moving = |v: Option<f64>, n: &str| v.filter(|v| *v > 0.0).map(|v| format!("{n} {}", part(v)));
            let two = [
                of(g.clock.filter(|c| *c > 0.0), " MHz"),
                of(g.memory_clock, " MHz memory"),
                moving(g.encoder, "encoding"),
                moving(g.decoder, "decoding"),
                Some(g.link.clone()).filter(|l| !l.is_empty()),
                Some(format!("slowed down {}", g.slowed)).filter(|_| !g.slowed.is_empty()),
            ];
            let join = |v: &[Option<String>]| v.iter().flatten().cloned().collect::<Vec<_>>().join("   ");
            for t in [join(&one), join(&two)].iter().filter(|t| !t.is_empty()) {
                let ink = if g.slowed.is_empty() { Ink::Dim } else { Ink::Watch };
                c.put(a.x, y, a.w, t, ink, false);
                y += 1;
            }
            let line: Vec<f32> = g.line.0.iter().copied().collect();
            c.graph(Area::new(a.x, y, a.w, tall), &line, heat(g.line.recent(3) - 0.2));
            y += tall + 1;
        }
        if self.gpus.no_tool {
            c.put(
                a.x,
                y,
                a.w,
                "NVIDIA's own tool, nvidia-smi, is not installed. Without it the card stays silent.",
                Ink::Watch,
                false,
            );
            y += 2;
        }
        let low = self.find.to_lowercase();
        let several = self.gpus.all.len() > 1;
        let list: Vec<_> = (self.gpus.users.iter())
            .filter_map(|u| {
                let p = self.table.all.get(&u.pid)?;
                let card = self.gpus.all.get(u.gpu).filter(|_| several).map_or(String::new(), |g| g.name.clone());
                p.program.to_lowercase().contains(&low).then(|| (p.program.clone(), p.pid, p.started, card, u.clone()))
            })
            .collect();
        if list.is_empty() {
            let t =
                if self.gpus.users.is_empty() { "No program uses it, or none was seen yet." } else { "Nothing found." };
            c.put(a.x, y, a.w, t, Ink::Dim, false);
            return;
        }
        let to = list.iter().map(|l| To::Process(l.1, l.2)).collect();
        let cols = [
            Col("Program", 0, false, 0),
            Col("Process", 9, true, 60),
            Col("Card", 20, false, if several { 90 } else { usize::MAX }),
            Col("Use", 10, false, if self.gpus.users.iter().any(|u| !u.what.is_empty()) { 70 } else { usize::MAX }),
            Col("% of the card", 13, true, 0),
            Col("Its memory", 10, true, 0),
        ];
        self.list(c, below(a, y), &cols, to, page, |i| {
            let (name, pid, _, card, u) = &list[i];
            vec![
                (name.clone(), Ink::Text),
                (pid.to_string(), Ink::Dim),
                (card.clone(), Ink::Dim),
                (u.what.into(), Ink::Dim),
                (u.busy.map_or("·".into(), percent), Ink::Text),
                (bytes(u.memory), Ink::Text),
            ]
        });
    }

    /// `all` has every single core too.
    pub(super) fn sensor_bars(&self, all: bool) -> Vec<(String, f64, String, Ink)> {
        let mut out = vec![];
        let warm = |now: f64, limit: f64| match now / limit {
            r if r > 0.97 => Ink::Bad,
            r if r > 0.88 => Ink::Watch,
            _ => Ink::Accent,
        };
        for h in self.sensors.heat.iter().filter(|h| all || !h.detail) {
            out.push((h.name.clone(), h.now / h.limit, format!("{:.0}°C", h.now), warm(h.now, h.limit)));
        }
        // NVIDIA's are not among the others.
        for g in self.gpus.all.iter().filter(|g| g.maker == crate::gpu::Maker::Nvidia) {
            if let Some(h) = g.heat {
                out.push((g.name.clone(), h / 95.0, format!("{h:.0}°C"), warm(h, 95.0)));
            }
            if let Some(f) = &g.fan {
                let share = f.trim_end_matches('%').parse().unwrap_or(0.0) / 100.0;
                out.push((format!("{} fan", g.name), share, f.clone(), Ink::Accent));
            }
        }
        for (n, rpm) in &self.sensors.fans {
            out.push((n.clone(), rpm / 3000.0, format!("{rpm:.0} rpm"), Ink::Accent));
        }
        for b in &self.sensors.batteries {
            // Mice and keyboards often only know a word.
            let worth = match b.state.as_str() {
                "full" => 1.0,
                "high" => 0.8,
                "low" => 0.15,
                "critical" => 0.05,
                _ => 0.5,
            };
            let v = b.level.map_or(b.state.clone(), part);
            out.push((
                b.name.clone(),
                b.level.unwrap_or(worth),
                v,
                if b.level.unwrap_or(worth) <= 0.15 && b.state != "charging" { Ink::Bad } else { Ink::Good },
            ));
        }
        out
    }

    pub(super) fn draw_sensors(&mut self, c: &mut Canvas, a: Area, page: &mut Page) {
        let bars = self.sensor_bars(true);
        let s = &self.sensors;
        let mut y = a.y;
        let head = s.hottest().map_or("No sensors were found.".into(), |h| {
            format!("{} is nearest to its limit: {:.0}°C of {:.0}°C", h.name, h.now, h.limit)
        });
        c.put(a.x, y, a.w, &head, Ink::Text, true);
        y += 1;
        let power = s.power.map(|w| format!("The processor takes {w:.0} W."));
        let own = s.batteries.iter().find(|b| b.own).map(|b| format!("The battery is {}.", b.state));
        let slow = (self.system.slowed > 0.0).then(|| "The processor slows itself down to stay cool.".to_string());
        let t: Vec<String> = [power, own, slow].into_iter().flatten().collect();
        if !t.is_empty() {
            c.put(a.x, y, a.w, &t.join(" "), Ink::Dim, false);
            y += 1;
        }
        let cols = [Col("Part", 0, false, 0), Col("", 30, false, 60), Col("Now", 10, true, 0)];
        self.list(c, below(a, y + 1), &cols, (0..bars.len()).map(To::Row).collect(), page, |i| {
            let (n, share, v, ink) = &bars[i];
            let full = (share.clamp(0.0, 1.0) * 30.0).round() as usize;
            vec![(n.clone(), Ink::Text), ("━".repeat(full), *ink), (v.clone(), Ink::Text)]
        });
    }
}
