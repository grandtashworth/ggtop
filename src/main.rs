//! ggtop: what is happening on this computer now, and why.

mod app;
mod budget;
mod canvas;
mod findings;
mod input;
mod inside;
#[cfg(feature = "window")]
mod paint;
mod prefs;
mod proc;
mod sys;
mod system;
mod table;
mod terminal;
mod text;
#[cfg(feature = "window")]
mod window;

use app::App;
use canvas::Canvas;
use input::{Colours, Event, Screen};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const HELP: &str = "\
ggtop: what is happening on this computer now, and why.

  ggtop                    in the terminal
  ggtop --window           in a window of its own (X11, or Wayland through XWayland)
  ggtop NAME or NUMBER     begin with this program or process
  ggtop --once             print a summary and end

  --colours NAME           terminal (yours), grandt or none
  --save                   keep the colours in your shell's dotfile: shows what it
                           would write, and writes it together with --execute
  --proc DIR, --sys DIR    read another /proc and /sys, such as the host's in a container
  --version, --help

Enter goes down one step, Esc comes back up, ? lists all keys.
";

#[derive(Default)]
struct Args {
    window: bool,
    once: bool,
    save: bool,
    execute: bool,
    colours: Option<Colours>,
    proc: Option<String>,
    sys: Option<String>,
    what: Option<String>,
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
            "--save" => a.save = true,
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
            _ if a.what.is_some() => return Err("One name or number at a time.".into()),
            _ => a.what = Some(o),
        }
    }
    Ok(Some(a))
}

fn main() -> ExitCode {
    match args().and_then(|a| a.map_or(Ok(()), run)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ggtop: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(a: Args) -> Result<(), String> {
    let colours = a.colours.unwrap_or_else(prefs::colours);
    if a.save {
        let said = prefs::save(colours, a.execute)?;
        println!("{}", if a.execute { said } else { format!("Would write {said}\nAdd --execute to do it.") });
        return Ok(());
    }
    proc::set_roots(a.proc, a.sys);
    if !std::path::Path::new(&proc::proc("stat")).exists() {
        return Err(format!("There is no {}. ggtop works on Linux only.", proc::proc("stat")));
    }
    let mut app = App::new(colours);
    app.tick();
    if let Some(w) = &a.what {
        app.start_at(w)?;
    }
    if a.once {
        std::thread::sleep(Duration::from_secs(1));
        app.system.look();
        app.table.look();
        return once(&app).map_err(|e| e.to_string());
    }
    if let Some(to) = a.snapshot {
        return snapshot(app, &to, a.size.unwrap_or((120, 40)), &a.keys, a.scale);
    }
    let r = if a.window { open_window(&mut app) } else { in_terminal(&mut app) };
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
fn open_window(app: &mut App) -> std::io::Result<()> {
    let mut w = window::Window::new()?;
    go(app, &mut w, true, |_| Ok(()))
}

#[cfg(not(feature = "window"))]
fn open_window(_: &mut App) -> std::io::Result<()> {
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
                app.table.look();
                app.tick();
            }
            '>' => app.handle(Event::Enter),
            '<' => app.handle(Event::Back),
            '^' => app.handle(Event::Up),
            '_' => app.handle(Event::Down),
            '\t' => app.handle(Event::Tab),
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
    let found = findings::findings(s, t);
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
    writeln!(o, "Network    in {}, out {}\n", text::rate(down), text::rate(up))?;
    writeln!(o, "{:<28} {:>9} {:>12} {:>10}", "Program", "Processes", "% of a core", "Memory")?;
    for p in t.programs.iter().take(10) {
        let name: String = p.name.chars().take(28).collect();
        writeln!(o, "{name:<28} {:>9} {:>12.1} {:>10}", p.count, p.cpu * 100.0, text::bytes(p.memory))?;
    }
    Ok(())
}
