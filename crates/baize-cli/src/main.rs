use baize_core::{
    recover_auto, recover_with_layer, scan_auto, scan_with_layer, LlmRecoverOptions, RecoveryLayer,
};
use baize_llm::LlmConfig;
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(name = "baize", about = "Baize disk recovery - NTFS Layer 1, 2 & 3")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Copy, Clone, Debug, ValueEnum)]
enum LayerArg {
    #[value(name = "1")]
    Layer1,
    #[value(name = "2")]
    Layer2,
    #[value(name = "3")]
    Layer3,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan an NTFS image for recoverable files
    Scan {
        #[arg(long)]
        image: String,

        #[arg(long, value_enum, default_value = "1")]
        layer: LayerArg,

        #[arg(long, conflicts_with = "layer")]
        auto: bool,

        #[arg(long)]
        json: bool,
    },
    /// Recover files from an NTFS image
    Recover {
        #[arg(long)]
        image: String,

        #[arg(long)]
        output: String,

        #[arg(long, value_enum, default_value = "1")]
        layer: LayerArg,

        #[arg(long, conflicts_with = "layer")]
        auto: bool,

        #[arg(long = "id")]
        ids: Vec<String>,

        #[arg(long)]
        llm: bool,

        #[arg(long)]
        no_llm_repair: bool,

        #[arg(long)]
        no_llm_reassemble: bool,

        #[arg(long)]
        no_llm_extract: bool,

        #[arg(long)]
        no_llm_quality: bool,

        #[arg(long)]
        no_llm_type_correction: bool,

        #[arg(long)]
        json: bool,
    },
}

fn main() {
    LlmConfig::load_dotenv();
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Scan {
            image,
            layer,
            auto,
            json,
        } => {
            let result = if auto {
                scan_auto(&image)?
            } else {
                scan_with_layer(&image, to_layer(layer))?
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print_scan_table(&result);
            }
        }
        Commands::Recover {
            image,
            output,
            layer,
            auto,
            ids,
            llm,
            no_llm_repair,
            no_llm_reassemble,
            no_llm_extract,
            no_llm_quality,
            no_llm_type_correction,
            json,
        } => {
            let parsed_ids = if ids.is_empty() {
                None
            } else {
                Some(parse_ids(&ids)?)
            };
            let ids_ref = parsed_ids.as_deref();
            let llm_opts = LlmRecoverOptions {
                enabled: llm,
                enable_naming: llm,
                enable_repair: llm && !no_llm_repair,
                enable_reassembly: llm && !no_llm_reassemble,
                enable_extraction: llm && !no_llm_extract,
                enable_quality_review: llm && !no_llm_quality,
                enable_type_correction: llm && !no_llm_type_correction,
            };
            let result = if auto {
                recover_auto(&image, &output, ids_ref, &llm_opts)?
            } else {
                recover_with_layer(&image, &output, to_layer(layer), ids_ref, &llm_opts)?
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print_recover_summary(&result);
            }
        }
    }

    Ok(())
}

fn to_layer(layer: LayerArg) -> RecoveryLayer {
    match layer {
        LayerArg::Layer1 => RecoveryLayer::Layer1,
        LayerArg::Layer2 => RecoveryLayer::Layer2,
        LayerArg::Layer3 => RecoveryLayer::Layer3,
    }
}

fn parse_ids(ids: &[String]) -> Result<Vec<u64>, Box<dyn std::error::Error>> {
    ids.iter()
        .map(|id| {
            if let Some(hex) = id.strip_prefix("0x").or_else(|| id.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16)
            } else {
                id.parse::<u64>()
            }
            .map_err(|e| e.into())
        })
        .collect()
}

fn print_scan_table(result: &baize_core::ScanResult) {
    println!("Image: {}", result.image);
    println!("Layer: {}", result.layer);

    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }

    if let Some(stats) = &result.tree_stats {
        println!(
            "Path confidence: high={} partial={} flat={}",
            stats.high, stats.partial, stats.flat
        );
    }

    if let Some(stats) = &result.carve_stats {
        if !stats.by_type.is_empty() {
            print!("Carve types:");
            for (k, v) in &stats.by_type {
                print!(" {k}={v}");
            }
            println!();
        }
    }

    println!(
        "Found: {} | Recoverable: {}",
        result.deleted_count, result.recoverable_count
    );

    let id_label = if result.layer == 3 { "Offset" } else { "MFT" };
    let conf_label = if result.layer == 3 { "Type" } else { "Conf." };
    println!(
        "{:<10} {:<8} {:<8} {:<12} {}",
        id_label, "Recov?", conf_label, "Size", "Path"
    );
    println!("{}", "-".repeat(80));

    for file in &result.files {
        let flag = if file.recoverable { "yes" } else { "no" };
        let id = file
            .disk_offset
            .map(|o| format!("0x{o:x}"))
            .unwrap_or_else(|| file.mft_index.to_string());
        let conf = if result.layer == 3 {
            let ty = file
                .corrected_file_type
                .clone()
                .or_else(|| file.file_type.clone())
                .unwrap_or_else(|| "-".into());
            match file.quality_score {
                Some(score) => format!("{ty}/{score}"),
                None => ty,
            }
        } else {
            file.path_confidence
                .map(|c| match c {
                    baize_ntfs::PathConfidence::High => "high".to_string(),
                    baize_ntfs::PathConfidence::Partial => "partial".to_string(),
                    baize_ntfs::PathConfidence::Flat => "flat".to_string(),
                })
                .unwrap_or_else(|| "-".into())
        };
        let path_display = if file.output_layout == Some(baize_ntfs::OutputLayout::Flat) {
            format!("{}  (-> _flat/)", file.path)
        } else if result.layer == 3 {
            format!("{}  (-> carved/)", file.path)
        } else {
            file.path.clone()
        };
        println!(
            "{:<10} {:<8} {:<8} {:<12} {}",
            id, flag, conf, file.size, path_display
        );
    }
}

fn print_recover_summary(result: &baize_core::RecoverResult) {
    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }

    println!(
        "Recovered {} file(s) to {} (layer {})",
        result.recovered.len(),
        result.output_dir,
        result.layer
    );
    if result.layer == 2 {
        println!(
            "  Tree layout: {} | Flat layout: {}",
            result.tree_recovered, result.flat_recovered
        );
    }
    if result.layer == 3 {
        println!("  Carved: {}", result.tree_recovered);
        if let Some(n) = result.llm_renamed {
            println!("  LLM renamed: {n}");
        }
        if let Some(n) = result.llm_repaired {
            println!("  LLM repaired: {n}");
        }
        if let Some(ref p) = result.llm_report_path {
            println!("  LLM report: {p}");
        }
    }
    for file in &result.recovered {
        println!(
            "  {} -> {} ({} bytes)",
            file.path, file.output_path, file.size
        );
    }
    if !result.skipped.is_empty() {
        println!("Skipped {} unrecoverable file(s)", result.skipped.len());
    }
}
