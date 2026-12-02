//! Installa l'ultima versione stabile di llama.cpp in una cartella dati
//! (ADR 0038), per provare lettura da GitHub, download, impronte ed estrazione.
//!
//! ```text
//! cargo run -p app-core --example aggiorna -- <cartella dati> <cuda|vulkan|cpu>
//! ```

use app_core::local::install::{Phase, Variant};
use app_core::local::{runtime, update};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("uso: aggiorna <cartella dati> <cuda|vulkan|cpu>");
        std::process::exit(2);
    }
    let variant = match args[1].as_str() {
        "cuda" => Variant::Cuda,
        "vulkan" => Variant::Vulkan,
        _ => Variant::Cpu,
    };
    let http = reqwest::Client::new();
    let release = update::fetch_latest(&http).await?;
    println!(
        "ultima versione stabile: {} → {}",
        release.version, release.build
    );

    let bin_dir = runtime::bin_dir(std::path::Path::new(&args[0]));
    std::fs::create_dir_all(&bin_dir)?;
    let mut last_percent = 0;
    let dir = update::install_release(&http, &bin_dir, &release, variant, |p| {
        let percent = p.done_bytes * 100 / p.total_bytes.max(1);
        if p.phase == Phase::Extract {
            println!("estrazione…");
        } else if percent >= last_percent + 25 {
            last_percent = percent;
            println!("scaricato {percent}%");
        }
    })
    .await?;
    println!("installata in {}", dir.display());
    Ok(())
}
