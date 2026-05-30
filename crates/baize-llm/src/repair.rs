use crate::client::{block_on_chat, LlmClient};
use crate::error::{LlmError, Result};
use crate::repairers::{
    repair_json_fragment, repair_markup_fragment, repair_pdf_trailer, repair_rtf_fragment,
    repair_sqlite_pages, repair_zip_central_directory, write_artifact,
};
use std::io::{Cursor, Write};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct RepairInput {
    pub path: String,
    pub data: Vec<u8>,
    pub extension: String,
}

#[derive(Debug, Clone)]
pub struct RepairOutput {
    pub output_path: String,
    pub repaired: bool,
    pub note: String,
    pub repair_kind: String,
    pub confidence: f32,
    pub validation_note: String,
}

pub fn repair_file(
    client: &LlmClient,
    output_dir: &Path,
    input: &RepairInput,
) -> Result<RepairOutput> {
    std::fs::create_dir_all(output_dir.join("repaired"))?;

    let safe_base = sanitize_base(&input.path);
    let ext = input.extension.to_ascii_lowercase();

    if matches!(ext.as_str(), "json") {
        if let Some(artifact) = repair_json_fragment(client, &input.data)? {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
    }

    if matches!(ext.as_str(), "xml" | "html" | "htm") {
        if let Some(artifact) = repair_markup_fragment(client, &input.data, &ext)? {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
    }

    if ext == "rtf" {
        if let Some(artifact) = repair_rtf_fragment(&input.data) {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
    }

    if ext == "sqlite" || ext == "db" {
        if let Some(artifact) = repair_sqlite_pages(&input.data) {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
    }

    if input.extension == "docx" {
        return repair_zip_xml(client, output_dir, input);
    }

    if input.extension == "zip" {
        if let Some(artifact) = repair_zip_central_directory(&input.data)? {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
        return repair_zip_xml(client, output_dir, input);
    }

    if input.extension == "pdf" {
        if let Some(artifact) = repair_pdf_trailer(&input.data) {
            let output_path = write_artifact(output_dir, &safe_base, &artifact)?;
            return Ok(output_from_artifact(output_path, artifact));
        }
    }

    Ok(RepairOutput {
        output_path: String::new(),
        repaired: false,
        note: "No repair applied".into(),
        repair_kind: "none".into(),
        confidence: 0.0,
        validation_note: "No supported repair matched".into(),
    })
}

fn repair_zip_xml(
    client: &LlmClient,
    output_dir: &Path,
    input: &RepairInput,
) -> Result<RepairOutput> {
    let cursor = Cursor::new(&input.data);
    if zip::ZipArchive::new(cursor).is_ok() {
        return Ok(RepairOutput {
            output_path: String::new(),
            repaired: false,
            note: "ZIP already valid".into(),
            repair_kind: "none".into(),
            confidence: 1.0,
            validation_note: "ZIP archive opened successfully".into(),
        });
    }

    let xml = extract_xml_fragment(&input.data);
    let Some(xml) = xml else {
        return Ok(RepairOutput {
            output_path: String::new(),
            repaired: false,
            note: "No XML fragment found".into(),
            repair_kind: "none".into(),
            confidence: 0.0,
            validation_note: "No Office XML root was found".into(),
        });
    };

    let system =
        "You repair truncated Office Open XML. Return ONLY the fixed XML with balanced tags.";
    let user = format!("Fix this truncated XML:\n{}", truncate_str(&xml, 8000));
    let fixed_xml = block_on_chat(client, system, &user)?;

    let xml_out = output_dir
        .join("repaired")
        .join(format!("{}_document.xml", sanitize_base(&input.path)));
    std::fs::write(&xml_out, fixed_xml.trim())?;

    let docx_out = output_dir
        .join("repaired")
        .join(format!("{}_repaired.docx", sanitize_base(&input.path)));
    repack_minimal_docx(&xml_out, &docx_out)?;

    Ok(RepairOutput {
        output_path: docx_out.display().to_string(),
        repaired: true,
        note: "Repaired XML and repacked minimal docx".into(),
        repair_kind: "office_xml_repack".into(),
        confidence: 0.7,
        validation_note: "Repacked minimal DOCX with repaired document.xml".into(),
    })
}

fn output_from_artifact(
    output_path: String,
    artifact: crate::repairers::RepairArtifact,
) -> RepairOutput {
    RepairOutput {
        output_path,
        repaired: true,
        note: artifact.validation_note.clone(),
        repair_kind: artifact.repair_kind,
        confidence: artifact.confidence,
        validation_note: artifact.validation_note,
    }
}

fn extract_xml_fragment(data: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(data);
    let start = text.find("<w:document")?;
    Some(text[start..].to_string())
}

fn repack_minimal_docx(xml_path: &Path, out_path: &Path) -> Result<()> {
    let file = std::fs::File::create(out_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);

    zip.start_file("[Content_Types].xml", options)
        .map_err(|e| LlmError::Zip(e.to_string()))?;
    zip.write_all(br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)
        .map_err(|e| LlmError::Zip(e.to_string()))?;

    zip.start_file("word/document.xml", options)
        .map_err(|e| LlmError::Zip(e.to_string()))?;
    let xml = std::fs::read(xml_path)?;
    zip.write_all(&xml)
        .map_err(|e| LlmError::Zip(e.to_string()))?;

    zip.finish().map_err(|e| LlmError::Zip(e.to_string()))?;
    Ok(())
}

fn sanitize_base(path: &str) -> String {
    path.replace('\\', "_").replace('/', "_").replace(':', "_")
}

fn truncate_str(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
