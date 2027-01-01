//! The panels of the first page, and how they share it.

use crate::canvas::Area;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Summary,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Net,
    Cores,
    Heat,
    Space,
    Waiting,
    Programs,
}

impl Panel {
    pub const ALL: [Panel; 11] = [
        Panel::Summary,
        Panel::Cpu,
        Panel::Memory,
        Panel::Gpu,
        Panel::Disk,
        Panel::Net,
        Panel::Cores,
        Panel::Heat,
        Panel::Space,
        Panel::Waiting,
        Panel::Programs,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Panel::Summary => "summary",
            Panel::Cpu => "cpu",
            Panel::Memory => "memory",
            Panel::Gpu => "gpu",
            Panel::Disk => "disk",
            Panel::Net => "network",
            Panel::Cores => "cores",
            Panel::Heat => "sensors",
            Panel::Space => "space",
            Panel::Waiting => "waiting",
            Panel::Programs => "programs",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Panel::Summary => "what stands out, in a sentence",
            Panel::Cpu => "the processor as a whole",
            Panel::Memory => "memory and swap",
            Panel::Gpu => "the graphics card: load, memory, heat, power",
            Panel::Disk => "what is read and written",
            Panel::Net => "what comes in and goes out",
            Panel::Cores => "each core on its own, and its speed",
            Panel::Heat => "temperatures, fans, batteries",
            Panel::Space => "how full the disks are",
            Panel::Waiting => "how often programs wait for processor, memory, disk",
            Panel::Programs => "the programs that use most",
        }
    }

    pub fn from_name(s: &str) -> Option<Panel> {
        let s = s.to_ascii_lowercase();
        Panel::ALL.into_iter().find(|p| p.name() == s).or(match s.as_str() {
            "processor" => Some(Panel::Cpu),
            "mem" | "ram" => Some(Panel::Memory),
            "graphics" | "vram" => Some(Panel::Gpu),
            "disks" | "io" => Some(Panel::Disk),
            "net" => Some(Panel::Net),
            "temp" | "temps" | "heat" | "fans" => Some(Panel::Heat),
            "pressure" => Some(Panel::Waiting),
            "top" => Some(Panel::Programs),
            _ => None,
        })
    }

    /// The usual ones. A computer without a graphics card has no empty panel for it.
    pub fn usual(gpu: bool) -> Vec<Panel> {
        let all = [Panel::Summary, Panel::Cpu, Panel::Memory, Panel::Gpu, Panel::Disk, Panel::Net, Panel::Programs];
        all.into_iter().filter(|p| gpu || *p != Panel::Gpu).collect()
    }

    /// Stands in the grid, in a frame.
    pub fn is_card(self) -> bool {
        !matches!(self, Panel::Summary | Panel::Programs)
    }
}

/// Places for `n` cards. The first row is the tallest when something follows below.
/// What does not fit is left out at the end.
pub fn grid(a: Area, n: usize, below: bool) -> (Vec<Area>, usize) {
    const LOW: usize = 4;
    if n == 0 || a.h < 3 || a.w < 12 {
        return (vec![], 0);
    }
    let most = (a.w / 34).max(1);
    let wish = match n {
        1..=3 => n,
        4 => 2,
        _ => (1..).find(|c| c * c >= n).unwrap_or(1),
    };
    let mut columns = wish.min(most);
    // Rather narrow cards than missing ones.
    while n.div_ceil(columns) * LOW > a.h && columns < n && a.w / (columns + 1) >= 22 {
        columns += 1;
    }
    let rows = n.div_ceil(columns).min((a.h / LOW).max(1));
    let heights: Vec<usize> = if below {
        let first = (a.h / 3).clamp(3, 13);
        let first = if rows > 1 { first.clamp(LOW, (a.h - (rows - 1) * LOW).max(LOW)) } else { first };
        let rest = if rows > 1 { (a.h - first) / (rows - 1) } else { 0 };
        std::iter::once(first.min(a.h)).chain((1..rows).map(|_| (a.h / 5).clamp(LOW, 7).min(rest))).collect()
    } else {
        (0..rows).map(|r| a.h / rows + usize::from(r < a.h % rows)).collect()
    };
    let (mut out, mut y, mut left) = (vec![], a.y, n.min(rows * columns));
    for (r, h) in heights.iter().enumerate() {
        // Full rows first, and the last row fills its width.
        let here = left.div_ceil(rows - r).clamp(1, columns);
        let room = a.w - (here - 1);
        let mut x = a.x;
        for i in 0..here {
            let w = room / here + usize::from(i >= here - room % here);
            out.push(Area::new(x, y, w, *h));
            x += w + 1;
        }
        left -= here;
        y += h;
    }
    (out, y - a.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lead_back() {
        assert!(Panel::ALL.iter().all(|p| Panel::from_name(p.name()) == Some(*p)));
        assert_eq!(Panel::from_name("NET"), Some(Panel::Net));
        assert_eq!(Panel::from_name("postgres"), None);
    }

    #[test]
    fn cards_never_overlap_or_leave_the_page() {
        for w in (1..240).step_by(7) {
            for h in 1..70 {
                for n in 0..=9 {
                    for below in [true, false] {
                        let a = Area::new(3, 2, w, h);
                        let (cards, used) = grid(a, n, below);
                        assert!(used <= h && cards.len() <= n, "{w} {h} {n}");
                        for (i, c) in cards.iter().enumerate() {
                            assert!(
                                c.x >= 3 && c.x + c.w <= 3 + w && c.y + c.h <= 2 + h && c.h >= 3 && c.w >= 12,
                                "{w} {h} {n} {c:?}"
                            );
                            for d in &cards[..i] {
                                assert!(c.x >= d.x + d.w || d.x >= c.x + c.w || c.y >= d.y + d.h || d.y >= c.y + c.h);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn grids_people_expect() {
        let rows = |w, h, n| {
            let c = grid(Area::new(0, 0, w, h), n, false).0;
            let mut r: Vec<usize> = c.iter().map(|c| c.y).collect();
            r.dedup();
            (c.len(), r.len())
        };
        assert_eq!(rows(118, 30, 4), (4, 2));
        assert_eq!(rows(118, 30, 5), (5, 2));
        assert_eq!(rows(118, 30, 3), (3, 1));
        // A tall narrow strip at the side of the screen.
        assert_eq!(rows(40, 60, 4), (4, 4));
        // A flat one along the edge.
        assert_eq!(rows(200, 6, 4), (4, 1));
    }
}
