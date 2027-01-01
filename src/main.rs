#![windows_subsystem = "windows"]

#[macro_use]
mod lang;
mod apps;
mod battery;
mod calendar;
mod caps;
mod claude;
mod clips;
mod convert;
mod count;
mod dnd;
mod draw;
mod edit;
mod english;
mod eyes;
mod film;
mod find;
mod fresh;
mod helper;
mod hotkey;
mod hush;
mod ics;
mod json;
mod kit;
mod launch;
mod lyrics;
mod net;
mod notes;
mod notify;
mod options;
mod pages;
mod panel;
mod pen;
mod phone;
mod pick;
mod ping;
mod play;
mod qr;
mod rec;
mod sample;
mod say;
mod scan;
mod screen;
mod share;
mod store;
mod switches;
mod tasks;
mod time;
mod toasts;
mod tools;
mod ui;
mod update;
mod usage;
mod walls;
mod watch;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    lang::inherit();
    match args.get(1).map(String::as_str) {
        Some("--scan") => {
            if scan::run().is_err() {
                std::process::exit(1);
            }
        }
        Some("--launch") if args.len() == 4 => launch::run(&args[2], &args[3]),
        Some("--yardimci") if args.len() == 3 => helper::run(args[2].parse().unwrap_or(0)),
        Some("--nobetci") if args.len() == 4 => watch::run(args[2].parse().unwrap_or(0), &args[3]),
        Some("--sozler") if args.len() == 3 => lyrics::print(&args[2]),
        Some("--cevir") if args.len() > 4 => convert::run(args[2].parse().unwrap_or(0), &args[3], &args[4..]),
        Some("--pano") if args.len() == 4 => clips::keep(args[2].parse().unwrap_or(0), &args[3]),
        Some("--panoya") if args.len() == 3 => clips::put_back(&args[2]),
        Some("--duvar") if args.len() == 3 => walls::daily(args[2].parse().unwrap_or(0)),
        Some("--cal") => helper::ring(),
        Some("--surum") if args.len() == 3 => update::check(args[2].parse().unwrap_or(0)),
        Some("--guncelle") if args.len() == 3 => update::install(args[2].parse().unwrap_or(0)),
        #[cfg(feature = "dev")]
        Some("--indir-dene") => update::try_download(),
        Some("--sec") if args.len() == 4 => pick::run(&args[2], args[3].parse().unwrap_or(0)),
        Some("--oyun") if args.len() == 6 => hush::run(args[3].parse().unwrap_or(100), args[4] == "1", &args[5]),
        Some("--kayit") if args.len() == 8 => {
            let n = |i: usize| args[i].parse().unwrap_or(0);
            film::run(args[2].parse().unwrap_or(0), (n(3), n(4), n(5), n(6)), &args[7]);
        }
        #[cfg(feature = "dev")]
        Some("--bos") => {}
        #[cfg(feature = "dev")]
        Some("--sesler") if args.len() == 3 => switches::print_sessions(&args[2]),
        #[cfg(feature = "dev")]
        Some("--film-oku") if args.len() == 3 => film::inspect(&args[2]),
        Some("--haber") => std::process::exit(say::run(&args[2..])),
        Some(claude::FLAG) => claude::hook(),
        Some("--telefon") if args.len() == 3 => share::run(args[2].parse().unwrap_or(0)),
        Some("--guc") if args.len() == 3 => kit::power(&args[2]),
        #[cfg(feature = "dev")]
        Some("--sec-ornek") if args.len() == 4 => pick::sample(&args[2], &args[3]),
        #[cfg(feature = "dev")]
        Some("--yakala") => pick::try_capture(),
        #[cfg(feature = "dev")]
        Some("--oku") if args.len() == 3 => pick::print(&args[2]),
        #[cfg(feature = "dev")]
        Some("--qr") if args.len() == 3 => qr::Qr::print(&args[2]),
        Some("--takvim") if args.len() == 3 => helper::calendar(args[2].parse().unwrap_or(0)),
        #[cfg(feature = "dev")]
        Some("--render") if args.len() == 3 => ui::render_samples(&args[2]),
        _ => ui::run(),
    }
}
