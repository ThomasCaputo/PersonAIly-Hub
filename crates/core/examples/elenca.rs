//! Elenca modelli e file di supporto di una cartella (ADR 0037), con il
//! tempo della scansione.
//!
//! ```text
//! cargo run -p app-core --example elenca -- <cartella>
//! ```

fn main() {
    let folder = std::env::args().nth(1).expect("uso: elenca <cartella>");
    let start = std::time::Instant::now();
    let library = app_core::models::scan_library(&[std::path::PathBuf::from(&folder)]);
    let scan = start.elapsed();
    for m in &library.models {
        println!(
            "{} | visione: {:?} | mtp: {:?} | lora: {} | bozze: {:?}",
            m.name,
            m.mmproj.as_deref().map(file),
            m.mtp.as_deref().map(file),
            m.loras.len(),
            m.draft_candidates
                .iter()
                .map(|p| file(p))
                .collect::<Vec<_>>()
        );
    }
    for o in &library.orphans {
        println!("senza modello: {} ({:?})", o.file_name, o.kind);
    }
    if let Some(first) = library.models.first() {
        let start = std::time::Instant::now();
        app_core::models::inspect(std::path::Path::new(&first.path));
        println!("scansione {scan:?}, un modello {:?}", start.elapsed());
    }
}

fn file(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
