use crate::layer2::scan_carved_files;
use crate::source::ensure_source_accessible;
use crate::types::{
    RecoveryLayer, TriageConfidence, TriageOptions, TriageScenario, TriageSignals, TriageSummary,
};
use crate::{CoreError, Result};
use baize_io::{open_read_only, BlockDevice};
use baize_ntfs::{fixup_mft_record, parse_mft_entry, BootSector, NtfsVolume, Recoverability};
use std::path::Path;

const MFT_SAMPLE_COUNT: u32 = 512;

#[derive(Debug, Clone)]
pub struct TriagePlan {
    pub scenario: TriageScenario,
    pub confidence: TriageConfidence,
    pub recommended_layer: RecoveryLayer,
    pub fallback_layers: Vec<RecoveryLayer>,
    pub signals: TriageSignals,
    pub reasoning: String,
    pub llm_assist_applied: bool,
}

impl TriagePlan {
    pub fn to_summary(&self, llm_policy_applied: Option<bool>) -> TriageSummary {
        TriageSummary {
            scenario: self.scenario,
            confidence: self.confidence,
            recommended_layer: layer_number(self.recommended_layer),
            reasoning: self.reasoning.clone(),
            signals: self.signals.clone(),
            llm_assist_applied: Some(self.llm_assist_applied),
            llm_policy_applied,
        }
    }
}

pub fn probe_image(image_path: &Path) -> Result<TriageSignals> {
    ensure_source_accessible(image_path)?;

    let mut device = open_read_only(image_path).map_err(|e| CoreError::Scan(e.to_string()))?;
    let mut boot_buf = [0u8; 512];
    device
        .read_sector(0, &mut boot_buf)
        .map_err(|e| CoreError::Scan(e.to_string()))?;

    let boot = match BootSector::parse(&boot_buf) {
        Ok(boot) => boot,
        Err(_) => {
            return Ok(TriageSignals {
                boot_valid: false,
                mft_parse_ratio: 0.0,
                mft_sample_count: 0,
                deleted_count: 0,
                recoverable_deleted: 0,
                l1_recoverable_count: 0,
                l2_recoverable_count: 0,
            });
        }
    };

    let record_size = boot.mft_record_size() as usize;
    let volume_bytes = device.total_sectors() * device.sector_size();
    let entry_count = estimate_mft_entries(&boot, volume_bytes);
    let sample_count = MFT_SAMPLE_COUNT.min(entry_count as u32).max(1);
    let mut parsed = 0u32;

    for index in 0..sample_count {
        let offset = boot.mft_byte_offset() + index as u64 * record_size as u64;
        let mut buf = vec![0u8; record_size];
        if device.read_bytes(offset, &mut buf).is_err() {
            continue;
        }
        fixup_mft_record(&mut buf, boot.bytes_per_sector as usize);
        if parse_mft_entry(index as u64, &buf).is_ok() {
            parsed += 1;
        }
    }

    let mft_parse_ratio = parsed as f64 / sample_count as f64;
    let mut deleted_count = 0usize;
    let mut recoverable_deleted = 0usize;

    if let Ok(mut volume) = NtfsVolume::open_image(image_path) {
        if let Ok(deleted) = volume.scan_deleted() {
            deleted_count = deleted.len();
            recoverable_deleted = deleted
                .iter()
                .filter(|entry| entry.recoverability == Recoverability::Recoverable)
                .count();
        }
    }

    let l2_recoverable_count = scan_carved_files(image_path)
        .ok()
        .map(|scan| scan.recoverable_count)
        .unwrap_or(0);

    Ok(TriageSignals {
        boot_valid: true,
        mft_parse_ratio,
        mft_sample_count: sample_count,
        deleted_count,
        recoverable_deleted,
        l1_recoverable_count: recoverable_deleted,
        l2_recoverable_count,
    })
}

pub fn classify_scenario(signals: &TriageSignals) -> TriagePlan {
    if !signals.boot_valid {
        return plan(
            TriageScenario::TotalDestruction,
            TriageConfidence::High,
            RecoveryLayer::Layer3,
            vec![],
            signals,
            "Boot sector invalid or not NTFS; metadata recovery unlikely.",
        );
    }

    if signals.recoverable_deleted > 0 {
        return plan(
            TriageScenario::AccidentalDelete,
            TriageConfidence::High,
            RecoveryLayer::Layer1,
            vec![RecoveryLayer::Layer2, RecoveryLayer::Layer3],
            signals,
            "Recoverable deleted MFT entries found; prefer Layer 1.",
        );
    }

    if signals.l2_recoverable_count > 0 {
        return plan(
            TriageScenario::QuickFormat,
            TriageConfidence::High,
            RecoveryLayer::Layer2,
            vec![RecoveryLayer::Layer3],
            signals,
            "Carved MFT records found without live deleted entries; prefer Layer 2.",
        );
    }

    if signals.mft_parse_ratio >= 0.3 {
        return plan(
            TriageScenario::QuickFormat,
            TriageConfidence::Low,
            RecoveryLayer::Layer2,
            vec![RecoveryLayer::Layer3],
            signals,
            "Boot and MFT region mostly intact but no recoverable deleted entries; prefer Layer 2.",
        );
    }

    if signals.mft_parse_ratio < 0.3 {
        let confidence = if signals.mft_parse_ratio < 0.1 {
            TriageConfidence::High
        } else {
            TriageConfidence::Low
        };
        return plan(
            TriageScenario::TotalDestruction,
            confidence,
            RecoveryLayer::Layer3,
            vec![],
            signals,
            "MFT region largely unreadable; prefer Layer 3 carving.",
        );
    }

    plan(
        TriageScenario::Unknown,
        TriageConfidence::Low,
        RecoveryLayer::Layer1,
        vec![RecoveryLayer::Layer2, RecoveryLayer::Layer3],
        signals,
        "Mixed or inconclusive signals; fall back through all layers.",
    )
}

pub fn build_triage_plan(image_path: &Path, opts: &TriageOptions) -> Result<TriagePlan> {
    let signals = probe_image(image_path)?;
    let mut plan = classify_scenario(&signals);

    if opts.llm_assist && plan.confidence == TriageConfidence::Low {
        if let Ok(client) = triage_llm_client() {
            let input = signals_input(&plan.signals);
            match baize_llm::assist_triage_scenario(
                &client,
                &input,
                layer_number(plan.recommended_layer),
            ) {
                Ok(assist) => {
                    plan = merge_with_llm_assist(plan, assist);
                    plan.llm_assist_applied = true;
                }
                Err(e) => {
                    plan.reasoning = format!("{} (LLM assist failed: {e})", plan.reasoning);
                }
            }
        }
    }

    Ok(plan)
}

pub fn layer_number(layer: RecoveryLayer) -> u8 {
    match layer {
        RecoveryLayer::Layer1 => 1,
        RecoveryLayer::Layer2 => 2,
        RecoveryLayer::Layer3 => 3,
    }
}

pub fn layers_to_try(plan: &TriagePlan) -> Vec<RecoveryLayer> {
    std::iter::once(plan.recommended_layer)
        .chain(plan.fallback_layers.iter().copied())
        .collect()
}

pub fn attach_scan_triage(
    result: &mut crate::types::ScanResult,
    image_path: &Path,
    opts: &crate::types::TriageOptions,
) -> Result<()> {
    if !opts.enabled {
        return Ok(());
    }
    let plan = build_triage_plan(image_path, opts)?;
    result.triage_summary = Some(plan.to_summary(None));
    Ok(())
}

fn plan(
    scenario: TriageScenario,
    confidence: TriageConfidence,
    recommended_layer: RecoveryLayer,
    fallback_layers: Vec<RecoveryLayer>,
    signals: &TriageSignals,
    reasoning: &str,
) -> TriagePlan {
    TriagePlan {
        scenario,
        confidence,
        recommended_layer,
        fallback_layers,
        signals: signals.clone(),
        reasoning: reasoning.into(),
        llm_assist_applied: false,
    }
}

fn estimate_mft_entries(boot: &BootSector, volume_bytes: u64) -> usize {
    let record_size = boot.mft_record_size().max(1024);
    let mft_bytes = volume_bytes.saturating_sub(boot.mft_byte_offset());
    let estimated = (mft_bytes / record_size).min(65536) as usize;
    estimated.max(256)
}

fn triage_llm_client() -> Result<baize_llm::LlmClient> {
    let config = baize_llm::LlmConfig::from_env().map_err(|e| CoreError::Recover(e.to_string()))?;
    baize_llm::LlmClient::new(config).map_err(|e| CoreError::Recover(e.to_string()))
}

fn signals_input(signals: &TriageSignals) -> baize_llm::TriageSignalsInput {
    baize_llm::TriageSignalsInput {
        boot_valid: signals.boot_valid,
        mft_parse_ratio: signals.mft_parse_ratio,
        mft_sample_count: signals.mft_sample_count,
        deleted_count: signals.deleted_count,
        recoverable_deleted: signals.recoverable_deleted,
        l1_recoverable_count: signals.l1_recoverable_count,
        l2_recoverable_count: signals.l2_recoverable_count,
    }
}

fn merge_with_llm_assist(
    mut plan: TriagePlan,
    assist: baize_llm::TriageAssistOutput,
) -> TriagePlan {
    let llm_layer = assist.recommended_layer.clamp(1, 3);
    let deterministic_layer = layer_number(plan.recommended_layer);
    let chosen_layer = llm_layer.max(deterministic_layer);

    plan.recommended_layer = match chosen_layer {
        1 => RecoveryLayer::Layer1,
        2 => RecoveryLayer::Layer2,
        _ => RecoveryLayer::Layer3,
    };
    plan.fallback_layers = fallback_after(plan.recommended_layer);
    if let Some(scenario) = parse_scenario_name(&assist.scenario) {
        plan.scenario = scenario;
    }
    plan.reasoning = format!(
        "{} LLM assist: {} (layer {llm_layer})",
        plan.reasoning, assist.reason
    );
    plan
}

fn fallback_after(layer: RecoveryLayer) -> Vec<RecoveryLayer> {
    match layer {
        RecoveryLayer::Layer1 => vec![RecoveryLayer::Layer2, RecoveryLayer::Layer3],
        RecoveryLayer::Layer2 => vec![RecoveryLayer::Layer3],
        RecoveryLayer::Layer3 => vec![],
    }
}

fn parse_scenario_name(raw: &str) -> Option<TriageScenario> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accidental_delete" | "accidentaldelete" | "delete" => {
            Some(TriageScenario::AccidentalDelete)
        }
        "quick_format" | "quickformat" | "format" => Some(TriageScenario::QuickFormat),
        "total_destruction" | "totaldestruction" | "destruction" => {
            Some(TriageScenario::TotalDestruction)
        }
        "unknown" => Some(TriageScenario::Unknown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_accidental_delete_when_recoverable_deleted_present() {
        let signals = TriageSignals {
            boot_valid: true,
            mft_parse_ratio: 0.9,
            mft_sample_count: 512,
            deleted_count: 3,
            recoverable_deleted: 2,
            l1_recoverable_count: 2,
            l2_recoverable_count: 0,
        };
        let plan = classify_scenario(&signals);
        assert_eq!(plan.scenario, TriageScenario::AccidentalDelete);
        assert_eq!(plan.recommended_layer, RecoveryLayer::Layer1);
    }

    #[test]
    fn classifies_quick_format_when_mft_ok_but_no_deleted() {
        let signals = TriageSignals {
            boot_valid: true,
            mft_parse_ratio: 0.8,
            mft_sample_count: 512,
            deleted_count: 0,
            recoverable_deleted: 0,
            l1_recoverable_count: 0,
            l2_recoverable_count: 4,
        };
        let plan = classify_scenario(&signals);
        assert_eq!(plan.scenario, TriageScenario::QuickFormat);
        assert_eq!(plan.recommended_layer, RecoveryLayer::Layer2);
    }

    #[test]
    fn classifies_total_destruction_when_boot_invalid() {
        let signals = TriageSignals {
            boot_valid: false,
            mft_parse_ratio: 0.0,
            mft_sample_count: 0,
            deleted_count: 0,
            recoverable_deleted: 0,
            l1_recoverable_count: 0,
            l2_recoverable_count: 0,
        };
        let plan = classify_scenario(&signals);
        assert_eq!(plan.scenario, TriageScenario::TotalDestruction);
        assert_eq!(plan.recommended_layer, RecoveryLayer::Layer3);
    }

    #[test]
    fn classifies_total_destruction_when_mft_parse_low() {
        let signals = TriageSignals {
            boot_valid: true,
            mft_parse_ratio: 0.1,
            mft_sample_count: 512,
            deleted_count: 0,
            recoverable_deleted: 0,
            l1_recoverable_count: 0,
            l2_recoverable_count: 0,
        };
        let plan = classify_scenario(&signals);
        assert_eq!(plan.scenario, TriageScenario::TotalDestruction);
        assert_eq!(plan.recommended_layer, RecoveryLayer::Layer3);
    }
}
