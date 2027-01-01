//! ggtop: what is happening on this computer now, and why.

mod app;
mod budget;
mod canvas;
mod findings;
mod gpu;
mod input;
mod inside;
#[cfg(feature = "window")]
mod paint;
mod panels;
mod prefs;
mod proc;
mod sensors;
mod sys;
mod system;
mod table;
mod terminal;
mod text;
#[cfg(feature = "window")]
mod window;

use app::App;
use canvas::Canvas;
use input::{Colours, Event, Place, Screen};
use panels::Panel;
use prefs::{Keep, Layout};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const HELP: &str = "\
ggtop: what is happening on this computer now, and why.

  ggtop                    the usual page, in the terminal
  ggtop PANEL...           only these panels: summary cpu memory gpu disk network
                           cores sensors space waiting programs
  ggtop LAYOUT             a layout you saved with the key s
  ggtop NAME or NUMBER     begin with this program or process
  ggtop --once             print a summary and end

  -w, --window             in a window of its own (X11, or Wayland through XWayland)
  --geometry 60x14+1800+0  the window's columns, rows and place
  -p, --program NAME       a program that is called like a panel or a layout
  --colours NAME           terminal (yours), grandt or none

  --save-as NAME           keep the given panels, colours and geometry as a layout
  --save                   keep them as the usual start
  --forget NAME            remove a layout
                           These show what they would write in your shell's dotfile,
                           and write it together with --execute
  --layouts                list the saved ones

  --proc DIR, --sys DIR    read another /proc and /sys, such as the host's in a container
  --version, --help

Enter goes down one step, Esc comes back up, e chooses panels, ? lists all keys.

Seeing everything without sudo: Linux keeps files, connections and disk use of other
people's processes, and of the system's, from ordinary users. The .deb allows ggtop to
see them for everybody. For a ggtop put in place by hand:

  sudo chown root FILE && sudo chmod 4755 FILE
";

#[derive(Default)]
struct Args {
    window: bool,
    once: bool,
    save: Option<String>,
    forget: Option<String>,
    layouts: bool,
    place: Option<Place>,
    program: Option<String>,
    execute: bool,
    colours: Option<Colours>,
    proc: Option<String>,
    sys: Option<String>,
    what: Vec<String>,
    snapshot: Option<String>,
    size: Option<(usize, usize)>,
    keys: String,
    scale: f32,
}

fn args() -> Result<Option<Args>, String> {
    let mut a = Args { scale: 1.0, ..Args::default() };
    let mut w = std::env::args().skip(1);
    while let Some(o) = w.next() {
        let mut value = || w.next().ok_or(format!("{o} needs a value."));
        match o.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("ggtop {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "-w" | "--window" => a.window = true,
            "--once" => a.once = true,
            "--save" => a.save = Some(String::new()),
            "--save-as" => a.save = Some(value()?),
            "--forget" => a.forget = Some(value()?),
            "--layouts" => a.layouts = true,
            "-p" | "--program" => a.program = Some(value()?),
            "-g" | "--geometry" => {
                a.place = Some(Place::read(&value()?).ok_or("--geometry is like 60x14 or 60x14+1800+0.")?);
            }
            "--execute" => a.execute = true,
            "--colours" | "--colors" => {
                let v = value()?;
                a.colours = Some(Colours::from_name(&v).ok_or("Colours are: terminal, grandt or none.")?);
            }
            "--proc" => a.proc = Some(value()?),
            "--sys" => a.sys = Some(value()?),
            // For tests and for pictures: a page after some keys, as text or as an image.
            "--snapshot" => a.snapshot = Some(value()?),
            "--keys" => a.keys = value()?,
            "--scale" => a.scale = value()?.parse().map_err(|_| "--scale needs a number.")?,
            "--size" => {
                let v = value()?;
                let n = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                a.size = Some(n.filter(|n| n.0 <= 1000 && n.1 <= 1000).ok_or("--size is like 120x40.")?);
            }
            o if o.starts_with('-') => return Err(format!("ggtop does not know {o}. See ggtop --help.")),
            _ => a.what.push(o),
        }
    }
    Ok(Some(a))
}

fn main() -> ExitCode {
    // Before anything else: from here on this is the person's own program.
    if let Err(e) = sys::settle() {
        eprintln!("ggtop: it cannot give up root, so it stops: {e}");
        return ExitCode::FAILURE;
    }
    match args().and_then(|a| a.map_or(Ok(()), run)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ggtop: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What the words on the command line mean: panels, a layout, or something that runs.
fn meaning(what: &[String], saved: &prefs::Saved) -> Result<(Option<Layout>, String, Option<String>), String> {
    if what.is_empty() {
        return Ok((saved.usual.clone(), String::new(), None));
    }
    let mut panels: Vec<Panel> = vec![];
    let mut strange = None;
    for w in what.iter().flat_map(|w| w.split(',')).filter(|w| !w.is_empty()) {
        match Panel::from_name(w) {
            Some(p) if !panels.contains(&p) => panels.push(p),
            Some(_) => {}
            None => strange = Some(w),
        }
    }
    match (strange, what) {
        (None, _) => Ok((Some(Layout { panels, place: None }), String::new(), None)),
        (Some(_), [one]) => Ok(match saved.layout(one) {
            Some(l) => (Some(l.clone()), one.clone(), None),
            None => (saved.usual.clone(), String::new(), Some(one.clone())),
        }),
        (Some(w), _) => Err(format!("There is no panel called {w}. See ggtop --help.")),
    }
}

fn run(a: Args) -> Result<(), String> {
    let saved = prefs::load();
    if a.layouts {
        for (n, l) in &saved.layouts {
            let p: Vec<_> = l.panels.iter().map(|p| p.name()).collect();
            println!("{n:<16} {}{}", p.join(" "), l.place.map_or(String::new(), |p| format!("   {p}")));
        }
        if saved.layouts.is_empty() {
            println!("None yet. Press s in ggtop, or use --save-as.");
        }
        return Ok(());
    }
    let (layout, name, mut running) = meaning(&a.what, &saved)?;
    if a.save.is_some() || a.forget.is_some() {
        let mut keep: Vec<Keep> = a.forget.into_iter().map(Keep::Forget).collect();
        if let Some(n) = a.save {
            if let Some(r) = running {
                return Err(format!("There is no panel called {r}. See ggtop --help."));
            }
            keep.extend(a.colours.map(Keep::Colours));
            if let Some(l) = layout.filter(|_| !a.what.is_empty() || !n.is_empty() || a.place.is_some()) {
                keep.push(Keep::Layout(n, Layout { place: a.place.or(l.place), ..l }));
            } else if !n.is_empty() || keep.is_empty() {
                return Err("Say which panels, such as: ggtop cpu gpu --save-as NAME".into());
            }
        }
        let said = prefs::save(&keep, a.execute)?;
        println!("{}", if a.execute { said } else { format!("{said}Add --execute to do it.") });
        return Ok(());
    }
    if a.proc.is_some() || a.sys.is_some() {
        sys::forget_rights().map_err(|e| e.to_string())?;
    }
    proc::set_roots(a.proc, a.sys);
    if !std::path::Path::new(&proc::proc("stat")).exists() {
        return Err(format!("There is no {}. ggtop works on Linux only.", proc::proc("stat")));
    }
    let mut app = App::new(a.colours.or(saved.colours).unwrap_or(Colours::Terminal));
    app.layout = name;
    let mut place = a.place;
    if let Some(l) = layout {
        app.panels = l.panels;
        place = place.or(l.place);
    }
    running = a.program.or(running);
    app.tick();
    if let Some(w) = &running {
        sys::raised(|| app.table.look());
        app.start_at(w)?;
    }
    if a.once {
        app.gpus.look(true, false);
        app.table.look();
        std::thread::sleep(Duration::from_secs(1));
        app.system.look();
        app.table.look();
        app.gpus.look(true, false);
        return match once(&app) {
            // `| head` has read enough.
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            r => r.map_err(|e| e.to_string()),
        };
    }
    if let Some(to) = a.snapshot {
        return snapshot(app, &to, a.size.unwrap_or((120, 40)), &a.keys, a.scale);
    }
    let r = if a.window { open_window(&mut app, place) } else { in_terminal(&mut app) };
    r.map_err(|e| e.to_string())
}

fn rich() -> bool {
    let set = |n| std::env::var(n).ok().filter(|v| !v.is_empty());
    let l = set("LC_ALL").or_else(|| set("LC_CTYPE")).or_else(|| set("LANG")).unwrap_or_default().to_lowercase();
    l.contains("utf-8") || l.contains("utf8")
}

fn in_terminal(app: &mut App) -> std::io::Result<()> {
    if !sys::is_terminal() {
        let e = "this is not a terminal. Use ggtop --once for a summary as text, or ggtop --window.";
        return Err(std::io::Error::other(e));
    }
    let mut t = terminal::Terminal::new()?;
    go(app, &mut t, rich(), |t| t.suspend())
}

#[cfg(feature = "window")]
fn open_window(app: &mut App, place: Option<Place>) -> std::io::Result<()> {
    let names: Vec<_> = app.panels.iter().map(|p| p.name()).collect();
    let title = match app.layout.as_str() {
        "" if app.panels.len() < 4 => format!("ggtop {}", names.join(" ")),
        "" => "ggtop".into(),
        n => format!("ggtop {n}"),
    };
    let mut w = window::Window::new(&title, place)?;
    go(app, &mut w, true, |_| Ok(()))
}

#[cfg(not(feature = "window"))]
fn open_window(_: &mut App, _: Option<Place>) -> std::io::Result<()> {
    Err(std::io::Error::other("this ggtop was built without the window."))
}

fn go<S: Screen>(
    app: &mut App,
    screen: &mut S,
    rich: bool,
    suspend: impl Fn(&mut S) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut page = Canvas::new(rich);
    let mut next = Instant::now() + app.beat();
    let mut changed = true;
    while !app.quit {
        if changed && !screen.hidden() {
            let (w, h) = screen.size();
            app.draw(&mut page, w, h);
            screen.show(&page, app.colours)?;
        }
        changed = false;
        for e in screen.wait(next.saturating_duration_since(Instant::now()))? {
            changed = true;
            if e == Event::Suspend {
                suspend(screen)?;
            } else {
                app.place = screen.place();
                app.handle(e);
                // What the next key or click means depends on what is on the page now.
                let (w, h) = screen.size();
                app.draw(&mut page, w, h);
            }
        }
        if Instant::now() >= next {
            app.tick();
            changed = true;
            next = Instant::now() + app.beat();
        } else if changed {
            next = next.min(Instant::now() + app.beat());
        }
    }
    Ok(())
}

/// Every key, then a picture. `~` waits for a moment and looks again. With a `%` in its
/// name there is a numbered picture after each key but `.`, which waits like `~`.
fn snapshot(mut app: App, to: &str, (w, h): (usize, usize), keys: &str, scale: f32) -> Result<(), String> {
    let mut page = Canvas::new(true);
    app.hurried = true;
    app.draw(&mut page, w, h);
    for (i, k) in keys.chars().enumerate() {
        match k {
            '~' | '.' => {
                std::thread::sleep(Duration::from_millis(250));
                sys::raised(|| app.table.look());
                app.tick();
            }
            '>' => app.handle(Event::Enter),
            '<' => app.handle(Event::Back),
            '^' => app.handle(Event::Up),
            '_' => app.handle(Event::Down),
            '\t' => app.handle(Event::Tab),
            '}' => app.handle(Event::Right),
            '{' => app.handle(Event::Left),
            k => app.handle(Event::Key(k)),
        }
        app.draw(&mut page, w, h);
        if k != '.' && to.contains('%') {
            picture(&page, &to.replace('%', &format!("{i:04}")), scale)?;
        }
    }
    if to.contains('%') {
        return Ok(());
    }
    if to == "-" {
        for y in 0..page.h {
            println!("{}", page.line(y));
        }
        return Ok(());
    }
    picture(&page, to, scale)
}

#[cfg(feature = "window")]
fn picture(page: &Canvas, to: &str, scale: f32) -> Result<(), String> {
    let mut p = paint::Painter::new(scale);
    p.paint(page);
    let mut out = format!("P6\n{} {}\n255\n", p.w, p.h).into_bytes();
    out.extend(p.pixels.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
    std::fs::write(to, out).map_err(|e| format!("{to}: {e}"))
}

#[cfg(not(feature = "window"))]
fn picture(_: &Canvas, _: &str, _: f32) -> Result<(), String> {
    Err("this ggtop was built without the window.".into())
}

fn once(app: &App) -> std::io::Result<()> {
    use std::io::Write;
    let (s, t) = (&app.system, &app.table);
    let mut o = std::io::stdout().lock();
    let found = findings::findings(s, t, &app.gpus);
    if found.is_empty() {
        writeln!(o, "{}", findings::calm(s))?;
    }
    for f in found {
        writeln!(o, "! {}", f.text)?;
    }
    let m = &s.memory;
    let (down, up) = s.traffic();
    writeln!(o, "\nProcessor  {:.0}% of {} cores, load {:.2}", s.all.busy() * 100.0, s.cores.len(), s.load[0])?;
    writeln!(
        o,
        "Memory     {} of {}, swap {}",
        text::bytes(m.used()),
        text::bytes(m.total),
        text::bytes(m.swap_used())
    )?;
    for d in s.disks.iter().filter(|d| d.is_real()) {
        let (r, w) = (text::rate(d.read), text::rate(d.write));
        writeln!(o, "Disk       {} {:.0}% busy, read {r}, written {w}", d.name, d.busy * 100.0)?;
    }
    for g in &app.gpus.all {
        let f = |v: Option<f64>, u: &str| v.map_or(String::new(), |v| format!(", {v:.0}{u}"));
        let busy = g.busy.map_or("silent".into(), |b| format!("{:.0}% busy", b * 100.0));
        let memory =
            if g.total > 0 { format!(", {} of {}", text::bytes(g.used), text::bytes(g.total)) } else { String::new() };
        writeln!(o, "Graphics   {} {busy}{memory}{}{}", g.name, f(g.heat, "°C"), f(g.power, " W"))?;
    }
    writeln!(o, "Network    in {}, out {}\n", text::rate(down), text::rate(up))?;
    writeln!(o, "{:<28} {:>9} {:>12} {:>10}", "Program", "Processes", "% of a core", "Memory")?;
    for p in t.programs.iter().take(10) {
        let name: String = p.name.chars().take(28).collect();
        writeln!(o, "{name:<28} {:>9} {:>12.1} {:>10}", p.count, p.cpu * 100.0, text::bytes(p.memory))?;
    }
    Ok(())
}
