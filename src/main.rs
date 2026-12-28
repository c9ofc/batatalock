#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod config;
mod feed;
mod files;
mod install;
mod net;
mod pack;
mod skin;
mod steam;
mod ui;
mod words;
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn log(text: &str) {
    use std::io::Write;
    let dir = steam::home();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("log.txt");
    let rotate = path.metadata().is_ok_and(|m| m.len() > 200_000);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(rotate)
        .append(!rotate)
        .open(path)
    {
        let _ = writeln!(f, "{:?}  {}", std::time::SystemTime::now(), text);
    }
}

fn cli(args: &[String]) -> Result<()> {
    let cmd = args[0].as_str();
    if cmd == "--verify-feed" {
        let path = Path::new(args.get(1).context("Supply a JSON file")?);
        let sig = Path::new(args.get(2).context("Supply its signature file")?);
        let pack = feed::verify_files(path, sig)?;
        println!(
            "Verified pack revision {} with {} files",
            pack.revision,
            pack.files.len()
        );
        return Ok(());
    }
    if cmd == "--prepare-feed" {
        let input = Path::new(args.get(1).context("Supply the site builder's JSON file")?);
        let root = Path::new(args.get(2).context("Supply the published site root")?);
        net::prepare_feed(input, root)?;
        println!("Wrote {}", root.join("pack-data.json").display());
        return Ok(());
    }
    if cmd == "--validate" {
        let p = pack::Pack::parse(&fs::read_to_string(
            args.get(1).context("Supply the path to pack-data.json")?,
        )?)?;
        println!("Valid pack with {} files", p.files.len());
        return Ok(());
    }
    if !matches!(
        cmd,
        "--look" | "--install" | "--apply" | "--update" | "--remove"
    ) {
        println!(
            "batatalock [--look|--install|--apply|--update|--remove] GAME_FOLDER [PACK_CODE or ROW_ID]\nbatatalock --verify-feed pack-data.json pack-data.json.sig\nbatatalock --validate pack-data.json\nbatatalock --prepare-feed builder.json PUBLIC_ROOT\nbatatalock --screenshot window.png"
        );
        ensure!(matches!(cmd, "--help" | "-h"), "Unknown command");
        return Ok(());
    }
    ensure!(
        args.len() <= if cmd == "--remove" { 2 } else { 3 },
        "Unexpected extra argument"
    );
    let cit = steam::citadel(Path::new(
        args.get(1).context("Supply the Deadlock game folder")?,
    ))
    .context("Deadlock’s game/citadel/gameinfo.gi was not found")?;
    println!("Game folder: {}", steam::display_path(&cit));
    let roots = steam::roots();
    if cmd == "--remove" {
        let removal = install::removal(&cit, &roots)?;
        files::execute(&cit, None, &removal, |_| {})?;
        println!(
            "Removed {} entries. Preserved {:?}",
            removal.changes.len(),
            removal.preserved
        );
        return Ok(());
    }
    let loaded = feed::load()?;
    if let Some(warning) = loaded.warning {
        eprintln!("{warning}");
    }
    let p = &loaded.pack;
    let mut s = install::installed(p, &cit)?;
    let mut only = None;
    if cmd == "--update" {
        if let Some(row) = args.get(2).filter(|id| *id != "all") {
            ensure!(
                row == "video" || p.base.iter().chain(&p.option).any(|o| o.id == *row),
                "Unknown row"
            );
            only = Some(row.as_str());
        }
    } else if let Some(code) = args.get(2) {
        let saved = s;
        s = p.explicit_selection(code)?;
        s.copy_pc(&saved);
    }
    if let Ok(v) = env::var("BATATALOCK_EXTREME") {
        s.extreme = v == "1";
    }
    if let Ok(v) = env::var("BATATALOCK_TEXTURES") {
        ensure!(
            matches!(v.as_str(), "sharp" | "blurred" | "flat"),
            "BATATALOCK_TEXTURES takes sharp, blurred or flat"
        );
        s.choices.insert("extreme".into(), v);
    }
    if let Ok(v) = env::var("BATATALOCK_SCALE") {
        if v == "keep" {
            s.choices.remove("video");
        } else {
            let n: u32 = v
                .parse()
                .context("BATATALOCK_SCALE takes 20 to 100, 144, 240, 360, or keep")?;
            ensure!(
                (20..=100).contains(&n) || matches!(n, 144 | 240 | 360),
                "BATATALOCK_SCALE takes 20 to 100, 144, 240, 360, or keep"
            );
            s.choices.insert("video".into(), v);
        }
    }
    if env::var("BATATALOCK_VIDEO").as_deref() == Ok("0") {
        s.video = false;
    }
    let plan = install::plan(p, &cit, &s, only, &roots)?;
    println!(
        "{} | pack {} | installed {} | up to date {} | download {} bytes",
        loaded.source,
        p.encode(&s),
        plan.installed,
        plan.current(),
        plan.bytes
    );
    for change in &plan.changes {
        println!("  {}", change.path.display());
    }
    if cmd == "--look" {
        return Ok(());
    }
    let plan = if skin::prepare(p, &s, |_| {})? {
        install::plan(p, &cit, &s, only, &roots)?
    } else {
        plan
    };
    files::execute(&cit, Some(p), &plan, |_| {})?;
    println!("Complete.");
    Ok(())
}

fn main() -> Result<()> {
    words::start();
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() {
        return app::launch(None);
    }
    if args[0] == "--screenshot" {
        return app::launch(Some(PathBuf::from(
            args.get(1).context("Supply the PNG output path")?,
        )));
    }
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
    cli(&args)
}
