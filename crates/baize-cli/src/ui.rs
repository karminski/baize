use baize_core::{RecoverResult, ScanResult, TriageConfidence, TriageScenario};
use baize_ntfs::{OutputLayout, PathConfidence};
use comfy_table::presets::UTF8_FULL;
use comfy_table::{Cell, ContentArrangement, Table};
use console::colors_enabled;
use indicatif::HumanBytes;
use owo_colors::OwoColorize;
pub use baize_tui::ProgressGuard;

pub fn use_styling() -> bool {
    colors_enabled() && std::env::var_os("NO_COLOR").is_none()
}

pub fn print_scan_table(result: &ScanResult) {
    let styled = use_styling();

    if styled {
        println!("{} {}", "Image:".bold(), result.image.cyan());
        println!("{} {}", "Layer:".bold(), format_layer(result.layer).green());
    } else {
        println!("Image: {}", result.image);
        println!("Layer: {}", result.layer);
    }

    if let Some(summary) = &result.triage_summary {
        print_triage_summary(summary, styled);
    }

    for warning in &result.warnings {
        print_warning(warning, styled);
    }

    if let Some(stats) = &result.tree_stats {
        let line = format!(
            "Path confidence: high={} partial={} flat={}",
            stats.high, stats.partial, stats.flat
        );
        if styled {
            println!("{}", line.dimmed());
        } else {
            println!("{line}");
        }
    }

    if let Some(stats) = &result.carve_stats {
        if !stats.by_type.is_empty() {
            let mut parts = Vec::new();
            for (k, v) in &stats.by_type {
                parts.push(format!("{k}={v}"));
            }
            let line = format!("Carve types: {}", parts.join(" "));
            if styled {
                println!("{}", line.dimmed());
            } else {
                println!("{line}");
            }
        }
    }

    let summary = if styled {
        format!(
            "Found: {} | Recoverable: {}",
            result.deleted_count.to_string().bold(),
            style_count(result.recoverable_count, true)
        )
    } else {
        format!(
            "Found: {} | Recoverable: {}",
            result.deleted_count, result.recoverable_count
        )
    };
    println!("{summary}");

    if result.files.is_empty() {
        return;
    }

    let id_label = if result.layer == 3 { "Offset" } else { "MFT" };
    let conf_label = if result.layer == 3 { "Type" } else { "Conf." };

    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(vec![id_label, "Recov?", conf_label, "Size", "Path"]);

    for file in &result.files {
        let id = file
            .disk_offset
            .map(|o| format!("0x{o:x}"))
            .unwrap_or_else(|| file.mft_index.to_string());
        let recov = style_recoverable(file.recoverable, styled);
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
            style_path_confidence(file.path_confidence, styled)
        };
        let path_display = if file.output_layout == Some(OutputLayout::Flat) {
            format!("{}  (-> _flat/)", file.path)
        } else if result.layer == 3 {
            format!("{}  (-> carved/)", file.path)
        } else {
            file.path.clone()
        };
        table.add_row(vec![
            Cell::new(id),
            Cell::new(recov),
            Cell::new(conf),
            Cell::new(HumanBytes(file.size).to_string()),
            Cell::new(path_display),
        ]);
    }

    println!("{table}");
}

pub fn print_recover_summary(result: &RecoverResult) {
    let styled = use_styling();

    for warning in &result.warnings {
        print_warning(warning, styled);
    }

    if let Some(summary) = &result.triage_summary {
        print_triage_summary(summary, styled);
    }

    let headline = if styled {
        format!(
            "Recovered {} file(s) to {} (layer {})",
            style_count(result.recovered.len(), !result.recovered.is_empty()),
            result.output_dir.cyan(),
            format_layer(result.layer).green()
        )
    } else {
        format!(
            "Recovered {} file(s) to {} (layer {})",
            result.recovered.len(),
            result.output_dir,
            result.layer
        )
    };
    println!("{headline}");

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
    if let Some(summary) = &result.dedupe_summary {
        println!(
            "  Dedupe: candidates={} groups={} selected={}",
            summary.total_candidates, summary.duplicate_groups, summary.selected_count
        );
    }

    if !result.recovered.is_empty() {
        let mut table = Table::new();
        table
            .load_preset(UTF8_FULL)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(vec!["Path", "Output", "Size"]);

        for file in &result.recovered {
            let mut output = file.output_path.clone();
            if let Some(path) = &file.llm_suggested_path {
                output = format!(
                    "{output}\n  suggested: {path} ({:?})",
                    file.llm_path_confidence
                );
            }
            table.add_row(vec![
                Cell::new(&file.path),
                Cell::new(output),
                Cell::new(HumanBytes(file.size).to_string()),
            ]);
        }
        println!("{table}");
    }

    if !result.skipped.is_empty() {
        let msg = format!("Skipped {} unrecoverable file(s)", result.skipped.len());
        if styled {
            println!("{}", msg.yellow());
        } else {
            println!("{msg}");
        }
    }
}

fn print_triage_summary(summary: &baize_core::TriageSummary, styled: bool) {
    let scenario = format_scenario(summary.scenario);
    let confidence = format_confidence(summary.confidence);
    if styled {
        println!(
            "{} scenario={} confidence={} recommended_layer={}",
            "Triage:".bold(),
            scenario.cyan(),
            confidence.yellow(),
            format_layer(summary.recommended_layer).green()
        );
        println!("  {}", summary.reasoning.dimmed());
    } else {
        println!(
            "Triage: scenario={scenario} confidence={confidence} recommended_layer={}",
            summary.recommended_layer
        );
        println!("  {}", summary.reasoning);
    }
}

fn print_warning(warning: &str, styled: bool) {
    if styled {
        eprintln!("{} {warning}", "warning:".yellow().bold());
    } else {
        eprintln!("warning: {warning}");
    }
}

fn format_layer(layer: u8) -> String {
    format!("L{layer}")
}

fn format_scenario(scenario: TriageScenario) -> String {
    match scenario {
        TriageScenario::AccidentalDelete => "accidental_delete".into(),
        TriageScenario::QuickFormat => "quick_format".into(),
        TriageScenario::TotalDestruction => "total_destruction".into(),
        TriageScenario::Unknown => "unknown".into(),
    }
}

fn format_confidence(confidence: TriageConfidence) -> String {
    match confidence {
        TriageConfidence::High => "high".into(),
        TriageConfidence::Low => "low".into(),
    }
}

fn style_recoverable(recoverable: bool, styled: bool) -> String {
    if !styled {
        return if recoverable {
            "yes".into()
        } else {
            "no".into()
        };
    }
    if recoverable {
        "yes".green().to_string()
    } else {
        "no".red().to_string()
    }
}

fn style_path_confidence(confidence: Option<PathConfidence>, styled: bool) -> String {
    let text = match confidence {
        Some(PathConfidence::High) => "high",
        Some(PathConfidence::Partial) => "partial",
        Some(PathConfidence::Flat) => "flat",
        None => "-",
    };
    if !styled {
        return text.into();
    }
    match confidence {
        Some(PathConfidence::High) => text.green().to_string(),
        Some(PathConfidence::Partial) => text.yellow().to_string(),
        Some(PathConfidence::Flat) => text.red().to_string(),
        None => text.dimmed().to_string(),
    }
}

fn style_count(count: usize, highlight: bool) -> String {
    if !use_styling() {
        return count.to_string();
    }
    if highlight {
        count.to_string().green().to_string()
    } else {
        count.to_string().dimmed().to_string()
    }
}
