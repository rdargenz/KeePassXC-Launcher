#[macro_use]
mod i18n;
mod app;
mod backup;
mod clients;
mod config;
mod icons;
mod index;
mod kdb;
mod merge;
mod ops;
mod report;
mod scan;
mod syslock;
mod sigmsg;
mod theme;
mod update;
mod vault;

/// App icon (the same as AppIcon.png): without it, eframe shows its default "e" in the Dock.
fn app_icon() -> eframe::egui::IconData {
    const PNG: &[u8] = include_bytes!("../../AppIcon.png");
    match image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        Ok(img) => {
            let img = img.resize(256, 256, image::imageops::FilterType::Lanczos3).into_rgba8();
            let (width, height) = img.dimensions();
            eframe::egui::IconData { rgba: img.into_raw(), width, height }
        }
        Err(_) => eframe::egui::IconData::default(),
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--version") {
        println!("{}", update::VERSION);
        return Ok(());
    }
    if std::env::args().any(|a| a == "--check-update" || a == "--apply-update") {
        config::ensure_sup();
        let apply = std::env::args().any(|a| a == "--apply-update");
        match update::check() {
            Ok(None) => println!("No update: running {} (source {})", update::VERSION, update::source()),
            Ok(Some(r)) => {
                println!("Available {} (running {})", r.version, update::VERSION);
                if apply {
                    match update::prepare(&r).and_then(|app| update::apply_and_restart(&app)) {
                        Ok(()) => println!("Update started: the app will be replaced and reopened."),
                        Err(e) => {
                            eprintln!("Error: {e}");
                            std::process::exit(1);
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--selftest") {
        config::ensure_sup();
        let rows = scan::collect(&|_| false, &Default::default());
        println!("{{\"rows\": {}, \"review\": {}, \"kpx\": {:?}}}", rows.len(), rows.iter().filter(|r| !r.flags.is_empty()).count(), ops::kpx_app());
        for g in scan::conflicts(&rows) {
            println!("conflict: {}", g.iter().map(|&i| rows[i].name.clone()).collect::<Vec<_>>().join(" | "));
        }
        let twins = rows.iter().filter(|r| !r.twin_paths.is_empty()).count();
        println!("files with identical copies: {twins}; rules: {}", clients::rules().len());
        // where the databases are, as the table shows it (location and folder)
        let mut locs: std::collections::BTreeMap<(String, String), usize> = Default::default();
        for r in &rows {
            let top = r.pretty.split('/').next().unwrap_or("").to_string();
            *locs.entry((r.loc.clone(), top)).or_default() += 1;
        }
        for ((loc, top), n) in locs {
            println!("location: {loc} · {top}: {n}");
        }
        println!("keepassxc-cli: {:?}", merge::cli());
        println!("screen locked: {}", syslock::screen_locked());
        return Ok(());
    }
    i18n::apply(i18n::choice(), false);
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_icon(app_icon()).with_inner_size([1280.0, 800.0]).with_min_inner_size([900.0, 560.0]).with_title("KeePassXC Launcher")
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    eframe::run_native("KeePassXC Launcher", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_decodes() {
        let i = super::app_icon();
        assert_eq!((i.width, i.height), (256, 256));
        // one pixel at the center of the white padlock must be opaque: the icon is not the empty fallback
        assert!(i.rgba.chunks(4).any(|p| p[3] == 255));
    }
}
