mod ui;

use baize_core::{
    attach_scan_triage, parse_device_source, parse_profile, recover_auto, recover_with_layer,
    scan_auto, scan_with_layer, search_by_features, CoreError, FeatureSearchOptions, LlmRecoverOptions,
    RecoveryLayer, RecoverySource, ScanResult, TriageOptions, DEFAULT_TRIAGE_LARGE_FILE_BYTES,
};
use baize_io::IoError;
use baize_io::{
    classify_source, dump_block_device, open_read_only, verify_dump_sha256, DumpOptions,
    SourceKind,
};
use baize_llm::{block_on_chat, LlmClient, LlmConfig};
use baize_ntfs::{CarveOptions, NtfsError};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use miette::Diagnostic;
use std::path::PathBuf;
use thiserror::Error;
use ui::{print_recover_summary, print_scan_table, ProgressGuard};

#[derive(Parser)]
#[command(name = "baize", about = "Baize disk recovery - NTFS Layer 1, 2 & 3")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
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
    /// Scan an NTFS image or live volume for recoverable files
    Scan {
        #[arg(long, conflicts_with = "device")]
        image: Option<String>,

        #[arg(long, conflicts_with = "image")]
        device: Option<String>,

        #[arg(long, value_enum, default_value = "1")]
        layer: LayerArg,

        #[arg(long, conflicts_with = "layer")]
        auto: bool,

        #[arg(long)]
        triage: bool,

        #[arg(long)]
        json: bool,

        /// Parallel worker count for Layer 2 MFT carve (default: 1 = single-threaded)
        #[arg(long, default_value_t = 1)]
        carve_threads: usize,
    },
    /// Recover files from an NTFS image or live volume
    Recover {
        #[arg(long, conflicts_with = "device")]
        image: Option<String>,

        #[arg(long, conflicts_with = "image")]
        device: Option<String>,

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
        dedupe: bool,

        #[arg(long)]
        auto_merge: bool,

        #[arg(long)]
        triage: bool,

        #[arg(long, default_value_t = 8)]
        triage_large_file_mb: u64,

        #[arg(long)]
        json: bool,

        /// Parallel worker count for Layer 2 MFT carve (default: 1 = single-threaded)
        #[arg(long, default_value_t = 1)]
        carve_threads: usize,
    },
    /// Search deleted files by content/features (clues → metadata + byte probe)
    Search {
        #[arg(long)]
        clues: String,

        #[arg(long, conflicts_with = "device")]
        image: Option<String>,

        #[arg(long, conflicts_with = "image")]
        device: Option<String>,

        #[arg(long, value_enum, default_value = "1")]
        layer: LayerArg,

        #[arg(long)]
        from_scan: Option<String>,

        #[arg(long)]
        json: bool,

        #[arg(long, default_value_t = 30)]
        max_probe: usize,

        /// Max MB to read per structured document (docx/xlsx/pdf) during content probe (default 2)
        #[arg(long, default_value_t = 2, visible_alias = "office-probe-mb")]
        file_probe_mb: usize,

        #[arg(long)]
        no_llm_rank: bool,

        #[arg(long)]
        no_llm_parse: bool,

        #[arg(long, default_value_t = 1)]
        probe_workers: usize,

        #[arg(long, default_value_t = 1)]
        carve_threads: usize,
    },
    Agent {
        #[arg(long, default_value = "./baize-recovered")]
        output: String,

        #[arg(long, default_value_t = 1)]
        carve_threads: usize,

        /// Parallel workers for feature content probe (overrides BAIZE_FEATURE_PROBE_WORKERS)
        #[arg(long)]
        probe_workers: Option<usize>,
    },
    TestAgentApi {
        /// User message sent to the model (default: hi)
        #[arg(long, default_value = "hi")]
        message: String,

        /// Override MODEL_NAME from .env for this probe only
        #[arg(long)]
        model: Option<String>,
    },
    /// Start local Web UI (same as running `baize` with no subcommand)
    Web {
        #[arg(long, default_value_t = 3847)]
        port: u16,

        #[arg(long)]
        no_open: bool,

        #[arg(long)]
        static_dir: Option<String>,

        /// Default Layer 2 MFT carve workers for new Web sessions (default: 1)
        #[arg(long, default_value_t = 1)]
        carve_threads: usize,

        /// Default feature content probe workers for new Web sessions (overrides BAIZE_FEATURE_PROBE_WORKERS)
        #[arg(long)]
        probe_workers: Option<usize>,
    },
    /// Dump a live Windows volume to a raw image for faster offline scanning
    Dump {
        /// Source volume, e.g. H: or \\.\H:
        #[arg(long)]
        device: String,

        /// Output raw image path (.img / .dd)
        #[arg(long)]
        output: String,

        /// Overwrite existing output file
        #[arg(long)]
        force: bool,

        /// Compute SHA256 while dumping
        #[arg(long)]
        sha256: bool,

        /// Re-read output and verify SHA256 after dump (implies --sha256)
        #[arg(long)]
        verify: bool,

        /// Read/write buffer size in MiB (default 4)
        #[arg(long, default_value_t = 4)]
        buffer_mb: usize,

        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Error, Diagnostic)]
enum CliError {
    #[error("specify exactly one of --image or --device")]
    #[diagnostic(code(baize::missing_source))]
    MissingSource,

    #[error("source not found or not accessible: {0}")]
    #[diagnostic(code(baize::source_not_found))]
    SourceNotFound(String),

    #[error("volume access denied for {path}: try running as Administrator ({detail})")]
    #[diagnostic(code(baize::volume_access_denied))]
    VolumeAccessDenied { path: String, detail: String },

    #[error("volume is not NTFS: {0}")]
    #[diagnostic(code(baize::not_ntfs))]
    NotNtfsVolume(String),

    #[error("failed to serialize JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Core(#[from] CoreError),

    #[error("agent: {0}")]
    Agent(#[from] baize_agent::AgentError),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("llm: {0}")]
    Llm(#[from] baize_llm::LlmError),

    #[error("web server: {0}")]
    Web(String),

    #[error("output already exists: {0} (use --force to overwrite)")]
    OutputAlreadyExists(String),

    #[error("insufficient disk space: need {needed} bytes, {available} available")]
    InsufficientDiskSpace { needed: u64, available: u64 },

    #[error("dump verify failed: expected sha256 {expected}, got {actual}")]
    VerifyMismatch { expected: String, actual: String },

    #[error("dump I/O error: {0}")]
    DumpIo(#[from] baize_io::IoError),
}

fn main() {
    LlmConfig::load_dotenv();
    if let Err(err) = run() {
        eprintln!("{:?}", miette::Report::new(err));
        std::process::exit(1);
    }
}

fn run() -> Result<(), CliError> {
    let cli = Cli::parse();

    match cli.command {
        None => {
            baize_server::run_web(baize_server::WebOptions::default())
                .map_err(|e| CliError::Web(e.to_string()))?;
        }
        Some(Commands::Web {
            port,
            no_open,
            static_dir,
            carve_threads,
            probe_workers,
        }) => {
            let opts = baize_server::WebOptions {
                port,
                open_browser: !no_open,
                static_dir: static_dir.map(PathBuf::from),
                default_carve_threads: carve_threads,
                default_probe_workers: probe_workers,
            };
            baize_server::run_web(opts).map_err(|e| CliError::Web(e.to_string()))?;
        }
        Some(Commands::Scan {
            image,
            device,
            layer,
            auto,
            triage,
            json,
            carve_threads,
        }) => {
            let source = resolve_source(image, device)?;
            let open_path = source.open_path();
            let triage_opts = scan_triage_options(triage);
            let carve_options = carve_options_from_threads(carve_threads);
            let progress = ProgressGuard::for_scan(
                scan_progress_label(layer, auto),
                open_path,
                !json && scan_uses_progress_ui(layer, auto),
            );
            let mut result = if auto {
                scan_auto(
                    open_path,
                    Some(&triage_opts),
                    progress.as_progress(),
                    carve_options,
                )?
            } else {
                let mut result = scan_with_layer(
                    open_path,
                    to_layer(layer),
                    progress.as_progress(),
                    carve_options,
                )?;
                attach_scan_triage(&mut result, open_path, &triage_opts)?;
                result
            };
            result.image = source.display_name().to_string();
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print_scan_table(&result);
            }
        }
        Some(Commands::Recover {
            image,
            device,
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
            dedupe,
            auto_merge,
            triage,
            triage_large_file_mb,
            json,
            carve_threads,
        }) => {
            let source = resolve_source(image, device)?;
            let open_path = source.open_path();
            let carve_options = carve_options_from_threads(carve_threads);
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
                enable_path_assist: llm,
                enable_dedupe: dedupe || auto_merge,
                enable_auto_merge: auto_merge,
                enable_triage: triage,
                triage_large_file_bytes: triage_large_file_mb * 1024 * 1024,
            };
            let progress = ProgressGuard::for_scan(
                recover_progress_label(layer, auto),
                open_path,
                !json && scan_uses_progress_ui(layer, auto),
            );
            let mut result = if auto {
                recover_auto(
                    open_path,
                    &output,
                    ids_ref,
                    &llm_opts,
                    progress.as_progress(),
                    carve_options,
                )?
            } else {
                recover_with_layer(
                    open_path,
                    &output,
                    to_layer(layer),
                    ids_ref,
                    &llm_opts,
                    progress.as_progress(),
                    carve_options,
                )?
            };
            result.image = source.display_name().to_string();
            if json {
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                print_recover_summary(&result);
            }
        }
        Some(Commands::Search {
            clues,
            image,
            device,
            layer,
            from_scan,
            json,
            max_probe,
            file_probe_mb,
            no_llm_rank,
            no_llm_parse,
            probe_workers,
            carve_threads,
        }) => {
            run_search(
                &clues,
                image,
                device,
                layer,
                from_scan,
                json,
                max_probe,
                file_probe_mb,
                no_llm_rank,
                no_llm_parse,
                probe_workers,
                carve_threads,
            )?;
        }
        Some(Commands::Agent {
            output,
            carve_threads,
            probe_workers,
        }) => {
            let output_dir = agent_output_dir(&output)?;
            baize_agent::run_agent_tui(output_dir, carve_threads, probe_workers)?;
        }
        Some(Commands::TestAgentApi { message, model }) => {
            run_test_agent_api(&message, model.as_deref())?;
        }
        Some(Commands::Dump {
            device,
            output,
            force,
            sha256,
            verify,
            buffer_mb,
            json,
        }) => {
            run_dump(
                &device,
                &output,
                force,
                sha256 || verify,
                verify,
                buffer_mb,
                json,
            )?;
        }
    }

    Ok(())
}

fn run_dump(
    device: &str,
    output: &str,
    force: bool,
    sha256: bool,
    verify: bool,
    buffer_mb: usize,
    json: bool,
) -> Result<(), CliError> {
    let source = parse_device_source(device).map_err(map_core_error)?;
    let open_path = source.open_path();
    if classify_source(open_path) == SourceKind::File {
        return Err(CliError::SourceNotFound(
            "dump requires a live volume (--device), not an image file".into(),
        ));
    }

    let output_path = PathBuf::from(output);
    if output_path.exists() {
        if force {
            std::fs::remove_file(&output_path)?;
        } else {
            return Err(CliError::OutputAlreadyExists(output_path.display().to_string()));
        }
    }

    let progress = ProgressGuard::for_scan("Volume dump", open_path, !json);
    let mut device_reader = open_read_only(open_path).map_err(map_io_error)?;
    let opts = DumpOptions {
        buffer_bytes: buffer_mb.saturating_mul(1024 * 1024).max(512),
        preallocate: true,
    };
    let result = dump_block_device(
        &mut device_reader,
        open_path,
        &output_path,
        &opts,
        progress.as_progress(),
        sha256,
    )
    .map_err(map_io_error)?;

    if verify {
        if let Some(ref digest) = result.sha256 {
            verify_dump_sha256(&output_path, digest).map_err(map_io_error)?;
        }
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        print_dump_summary(&result, verify);
    }
    Ok(())
}

fn print_dump_summary(result: &baize_io::DumpResult, verified: bool) {
    use indicatif::HumanBytes;

    println!("Volume dump complete");
    println!("  Source:  {}", result.source_path.display());
    println!("  Output:  {}", result.output_path.display());
    println!(
        "  Size:    {} ({} sectors x {} bytes)",
        HumanBytes(result.total_bytes),
        result.total_bytes / result.sector_size,
        result.sector_size
    );
    println!("  Elapsed: {:.2}s", result.elapsed_ms as f64 / 1000.0);
    if let Some(ref digest) = result.sha256 {
        println!("  SHA256:  {digest}");
        if verified {
            println!("  Verify:  OK");
        }
    }
    println!(
        "\nNext: baize scan --image {} --auto",
        result.output_path.display()
    );
}

fn map_io_error(err: baize_io::IoError) -> CliError {
    match err {
        baize_io::IoError::VolumeAccessDenied { path, detail } => {
            CliError::VolumeAccessDenied { path, detail }
        }
        baize_io::IoError::SourceNotAccessible(path) => CliError::SourceNotFound(path),
        baize_io::IoError::LiveVolumeUnsupported(path) => {
            CliError::SourceNotFound(format!("{path} (live volume access requires Windows)"))
        }
        baize_io::IoError::InvalidSourcePath(msg) => CliError::SourceNotFound(msg),
        baize_io::IoError::OutputAlreadyExists { path } => CliError::OutputAlreadyExists(path),
        baize_io::IoError::InsufficientDiskSpace { needed, available } => {
            CliError::InsufficientDiskSpace { needed, available }
        }
        baize_io::IoError::VerifyMismatch { expected, actual } => {
            CliError::VerifyMismatch { expected, actual }
        }
        other => CliError::DumpIo(other),
    }
}

#[derive(Serialize)]
struct SearchCliOutput {
    profile: baize_core::SearchProfile,
    hits: Vec<baize_core::ContentHit>,
}

fn run_search(
    clues: &str,
    image: Option<String>,
    device: Option<String>,
    layer: LayerArg,
    from_scan: Option<String>,
    json: bool,
    max_probe: usize,
    file_probe_mb: usize,
    no_llm_rank: bool,
    no_llm_parse: bool,
    probe_workers: usize,
    carve_threads: usize,
) -> Result<(), CliError> {
    let source = resolve_source(image, device)?;
    let open_path = source.open_path();
    let carve_options = carve_options_from_threads(carve_threads);

    let scan = if let Some(path) = from_scan {
        let data = std::fs::read_to_string(&path)?;
        serde_json::from_str::<ScanResult>(&data)?
    } else {
        let progress = ProgressGuard::for_scan(
            scan_progress_label(layer, false),
            open_path,
            !json && scan_uses_progress_ui(layer, false),
        );
        let mut result = scan_with_layer(
            open_path,
            to_layer(layer),
            progress.as_progress(),
            carve_options,
        )?;
        result.image = source.display_name().to_string();
        result
    };

    let llm_client = optional_llm_client();
    let mut opts = FeatureSearchOptions::from_env();
    opts.max_probe_files = max_probe;
    opts.probe_workers = probe_workers;
    opts.enable_llm_rank = !no_llm_rank;
    opts.enable_llm_parse = !no_llm_parse;
    opts.llm_client = llm_client;

    let digest_json = baize_agent::scan_digest_json(&scan);
    let mut profile = parse_profile(
        clues,
        opts.llm_client.as_ref(),
        opts.enable_llm_parse,
        digest_json.as_deref(),
    )?;
    if file_probe_mb > 0 {
        profile.file_probe_limit = Some(file_probe_mb.saturating_mul(1024 * 1024));
    }
    let hits = search_by_features(open_path, &scan, profile.clone(), opts, None)?;

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&SearchCliOutput { profile, hits })?
        );
    } else {
        print_search_table(&profile, &hits);
        eprintln!(
            "\nRecover with: baize recover --id <mft_index> --device ... or --image ... --output <dir>"
        );
    }
    Ok(())
}

fn optional_llm_client() -> Option<LlmClient> {
    let (config, _) = LlmConfig::from_env_with_report().ok()?;
    config.validate_for_use().ok()?;
    LlmClient::new(config).ok()
}

fn print_search_table(profile: &baize_core::SearchProfile, hits: &[baize_core::ContentHit]) {
    println!("Feature search: {}", profile.description);
    if hits.is_empty() {
        println!("No matching files.");
        return;
    }
    println!("{:<8} {:<6} {}", "MFT", "SCORE", "PATH");
    for h in hits {
        println!("{:<8} {:<6.1} {}", h.mft_index, h.score, h.path);
        for ev in &h.evidence {
            println!("         {:?}", ev);
        }
    }
}

fn run_test_agent_api(message: &str, model_override: Option<&str>) -> Result<(), CliError> {
    let (mut config, report) = LlmConfig::from_env_with_report()?;
    if let Some(model) = model_override {
        config.model_name = model.to_string();
        println!("[baize] model override: {model}");
    }
    LlmConfig::print_startup_diagnostics(&report, &config);
    config.validate_for_use().map_err(CliError::Llm)?;

    let base_url = config.base_url.clone();
    let model = config.model_name.clone();
    let key_len = config.api_key.len();
    let client = LlmClient::new(config)?;

    println!("[baize] test-agent-api: sending user message: {message:?}");
    println!(
        "[baize] POST {}/chat/completions (model={model})",
        base_url.trim_end_matches('/')
    );

    match block_on_chat(
        &client,
        "You are a helpful assistant. Reply briefly.",
        message,
    ) {
        Ok(reply) => {
            let trimmed = reply.trim();
            let char_count = trimmed.chars().count();
            let preview: String = trimmed.chars().take(300).collect();
            println!("[baize] test-agent-api: SUCCESS — LLM responded");
            println!("[baize] response ({char_count} chars): {preview}");
            if char_count > 300 {
                println!("[baize] (preview truncated)");
            }
            Ok(())
        }
        Err(err) => {
            eprintln!("[baize] test-agent-api: FAILED — LLM call error");
            eprintln!("[baize] {err}");
            let err_str = err.to_string();
            if err_str.contains("401") && key_len > 0 {
                eprintln!(
                    "[baize] note: auth_key_len={key_len} — Authorization header was sent; \
                     401 often means the key or model is invalid for this endpoint/region, not a missing header."
                );
                eprintln!(
                    "[baize] try: --model qwen-plus   or verify key at DashScope console (China vs intl URL)"
                );
            }
            Err(CliError::Llm(err))
        }
    }
}

fn agent_output_dir(base: &str) -> Result<String, CliError> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let path = PathBuf::from(base).join(format!("session-{stamp}"));
    std::fs::create_dir_all(&path)?;
    Ok(path.display().to_string())
}

fn resolve_source(
    image: Option<String>,
    device: Option<String>,
) -> Result<RecoverySource, CliError> {
    match (image, device) {
        (Some(path), None) => {
            let source = RecoverySource::from_image(PathBuf::from(path));
            source.validate().map_err(map_core_error)?;
            Ok(source)
        }
        (None, Some(device)) => parse_device_source(&device).map_err(map_core_error),
        (None, None) => Err(CliError::MissingSource),
        (Some(_), Some(_)) => Err(CliError::MissingSource),
    }
}

fn map_core_error(err: CoreError) -> CliError {
    match err {
        CoreError::SourceNotFound(path) => CliError::SourceNotFound(path),
        CoreError::Io(IoError::VolumeAccessDenied { path, detail }) => {
            CliError::VolumeAccessDenied { path, detail }
        }
        CoreError::Io(IoError::LiveVolumeUnsupported(path)) => {
            CliError::SourceNotFound(format!("{path} (live volume access requires Windows)"))
        }
        CoreError::Io(IoError::InvalidSourcePath(msg)) => CliError::SourceNotFound(msg),
        CoreError::Ntfs(NtfsError::NotNtfsVolume) => {
            CliError::NotNtfsVolume("expected NTFS volume".into())
        }
        other => CliError::Core(other),
    }
}

fn to_layer(layer: LayerArg) -> RecoveryLayer {
    match layer {
        LayerArg::Layer1 => RecoveryLayer::Layer1,
        LayerArg::Layer2 => RecoveryLayer::Layer2,
        LayerArg::Layer3 => RecoveryLayer::Layer3,
    }
}

fn parse_ids(ids: &[String]) -> Result<Vec<u64>, CliError> {
    ids.iter()
        .map(|id| {
            if let Some(hex) = id.strip_prefix("0x").or_else(|| id.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16)
            } else {
                id.parse::<u64>()
            }
            .map_err(|e| CoreError::Recover(format!("invalid id '{id}': {e}")).into())
        })
        .collect()
}

fn scan_triage_options(enabled: bool) -> TriageOptions {
    TriageOptions {
        enabled,
        llm_assist: false,
        large_file_bytes: DEFAULT_TRIAGE_LARGE_FILE_BYTES,
    }
}

fn scan_progress_label(layer: LayerArg, auto: bool) -> &'static str {
    if auto {
        return "Auto scan";
    }
    match layer {
        LayerArg::Layer1 => "Layer 1 MFT scan",
        LayerArg::Layer2 => "Layer 2 MFT carve scan",
        LayerArg::Layer3 => "Layer 3 magic carve scan",
    }
}

fn recover_progress_label(layer: LayerArg, auto: bool) -> &'static str {
    if auto {
        return "Auto recovery";
    }
    match layer {
        LayerArg::Layer1 => "Layer 1 recovery",
        LayerArg::Layer2 => "Layer 2 MFT carve recovery",
        LayerArg::Layer3 => "Layer 3 magic carve recovery",
    }
}

fn scan_uses_progress_ui(layer: LayerArg, auto: bool) -> bool {
    auto || matches!(layer, LayerArg::Layer2 | LayerArg::Layer3)
}

fn carve_options_from_threads(workers: usize) -> CarveOptions {
    CarveOptions {
        workers,
        ..CarveOptions::default()
    }
    .normalized()
}
