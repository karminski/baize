use crate::client::{block_on_chat, LlmClient};
use crate::error::Result;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct DebrisSample {
    pub carve_id: u64,
    pub sample: String,
}

pub fn write_extraction_report(
    client: &LlmClient,
    output_dir: &Path,
    debris: &[DebrisSample],
) -> Result<String> {
    if debris.is_empty() {
        return Ok(String::new());
    }

    let mut user = String::from("Extract entities from these recovery debris samples:\n");
    for d in debris {
        user.push_str(&format!(
            "\n--- offset 0x{:x} ---\n{}\n",
            d.carve_id, d.sample
        ));
    }
    let system = "You are a forensic analyst. Produce a markdown report in Chinese titled 《残骸线索分析报告》 with sections: 人名, 证件号, 金融信息, 关键词, 聊天片段, 备注. Be concise.";

    let report = block_on_chat(client, system, &user)?;
    std::fs::create_dir_all(output_dir)?;
    let path = output_dir.join("llm_report.md");
    std::fs::write(&path, &report)?;
    Ok(path.display().to_string())
}
