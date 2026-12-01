//! 知识库解析器注册表：按文档类型选择纯文本提取实现。
//!
//! 边界：
//! - 只负责“字节 → 纯文本”；切片、索引与权限由摄取链路负责；
//! - PDF / DOCX / XLSX 均为尽力提取文本，扫描件与图片不在此层做 OCR；
//! - 解析失败返回可直接展示给上传者的中文原因。

use std::io::{Cursor, Read};

use calamine::Reader;
use quick_xml::events::Event;

use crate::domain::KbParser;
use crate::service::knowledge_ingest::{MarkdownTextParser, is_supported_doc_type};

/// 生产解析器：Markdown / TXT / PDF / DOCX / XLSX。
pub struct DocumentParser;

impl KbParser for DocumentParser {
    fn supports(&self, doc_type: &str) -> bool {
        is_supported_doc_type(doc_type)
    }

    fn parse(&self, doc_type: &str, bytes: &[u8]) -> Result<String, String> {
        let doc_type = doc_type.trim().to_ascii_lowercase();
        match doc_type.as_str() {
            "markdown" | "md" | "text" | "txt" => {
                MarkdownTextParser.parse(doc_type.as_str(), bytes)
            }
            "pdf" => extract_pdf(bytes),
            "docx" => extract_docx(bytes),
            "xlsx" => extract_xlsx(bytes),
            other => Err(format!(
                "暂不支持文档类型 {other}，当前支持 Markdown / TXT / PDF / DOCX / XLSX"
            )),
        }
    }
}

/// PDF：提取文本层；扫描件仍需要先 OCR。
fn extract_pdf(bytes: &[u8]) -> Result<String, String> {
    pdf_extract::extract_text_from_mem(bytes).map_err(|error| format!("PDF 解析失败: {error}"))
}

/// DOCX：读取 `word/document.xml`，拼接 `<w:t>` 文本，段落与单元格保留分隔。
fn extract_docx(bytes: &[u8]) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("DOCX 解析失败: {error}"))?;
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .map_err(|error| format!("DOCX 缺少正文: {error}"))?
        .read_to_string(&mut xml)
        .map_err(|error| format!("DOCX 正文读取失败: {error}"))?;

    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut text = String::new();
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) if element.local_name().as_ref() == b"t" => {
                in_text = true;
            }
            Ok(Event::End(element)) => match element.local_name().as_ref() {
                b"t" => in_text = false,
                b"p" => text.push('\n'),
                b"tc" => text.push('\t'),
                _ => {}
            },
            Ok(Event::Text(value)) if in_text => {
                if let Ok(content) = value.xml_content() {
                    text.push_str(&content);
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("DOCX 正文解析失败: {error}")),
        }
    }
    Ok(text)
}

/// XLSX：逐工作表输出；单元格以制表符分隔，空行跳过。
fn extract_xlsx(bytes: &[u8]) -> Result<String, String> {
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|error| format!("XLSX 解析失败: {error}"))?;
    let sheets = workbook.sheet_names().to_owned();
    let mut text = String::new();
    for sheet in sheets {
        let range = workbook
            .worksheet_range(&sheet)
            .map_err(|error| format!("XLSX 工作表「{sheet}」读取失败: {error}"))?;
        text.push_str(&format!("# {sheet}\n"));
        for row in range.rows() {
            let cells: Vec<String> = row
                .iter()
                .map(ToString::to_string)
                .filter(|cell| !cell.trim().is_empty())
                .collect();
            if !cells.is_empty() {
                text.push_str(&cells.join("\t"));
                text.push('\n');
            }
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn dispatches_markdown_and_rejects_unknown() {
        let parser = DocumentParser;
        assert_eq!(parser.parse("markdown", "你好".as_bytes()).unwrap(), "你好");
        assert!(parser.supports("pdf"));
        assert!(parser.supports("DOCX"));
        assert!(!parser.supports("png"));
        assert!(parser.parse("png", b"x").is_err());
    }

    #[test]
    fn rejects_invalid_pdf_and_xlsx_without_panicking() {
        let parser = DocumentParser;
        assert!(parser.parse("pdf", b"not a pdf").is_err());
        assert!(parser.parse("xlsx", b"not a zip").is_err());
    }

    #[test]
    fn extracts_docx_paragraph_text() {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("word/document.xml", options).unwrap();
            writer
                .write_all(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>主板维修</w:t></w:r></w:p>
    <w:p><w:r><w:t>先检查供电</w:t></w:r></w:p>
  </w:body>
</w:document>"#
                        .as_bytes(),
                )
                .unwrap();
            writer.finish().unwrap();
        }
        let text = extract_docx(buffer.get_ref()).unwrap();
        assert!(text.contains("主板维修"));
        assert!(text.contains("先检查供电"));
    }
}
