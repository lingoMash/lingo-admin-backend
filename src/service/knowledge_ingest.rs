//! 知识摄取：Markdown/TXT 解析、稳定切片与文档处理。
//!
//! 边界：
//! - 解析与切片是纯函数端口，便于单测与后续替换为 PDF / DOCX 解析器；
//! - 任务只处理已关联 `sys_file` 的文档；外部来源在 v1 不支持；
//! - 切片按字符上限切分并保留段落边界，重复摄取得到相同序号与内容。

use async_trait::async_trait;

use crate::domain::KnowledgeRepository;
use crate::domain::knowledge::{KbChunkDraft, KbChunker, KbParser};
use crate::domain::llm::estimate_text_tokens;
use crate::service::file::{FileService, decode_text};

/// 单个切片字符上限。
pub const CHUNK_MAX_CHARS: usize = 800;
/// 单文档切片数量上限，防止超大文件拖垮摄取。
pub const MAX_CHUNKS_PER_DOC: usize = 5000;

/// Markdown / TXT 解析器：复用文件模块的编码探测。
pub struct MarkdownTextParser;

impl KbParser for MarkdownTextParser {
    fn supports(&self, doc_type: &str) -> bool {
        matches!(
            doc_type.trim().to_ascii_lowercase().as_str(),
            "markdown" | "md" | "text" | "txt"
        )
    }

    fn parse(&self, doc_type: &str, bytes: &[u8]) -> Result<String, String> {
        if !self.supports(doc_type) {
            return Err(format!(
                "暂不支持文档类型 {doc_type}，v1 仅支持 Markdown / TXT"
            ));
        }
        let (text, _) = decode_text(bytes).map_err(|error| error.message().to_string())?;
        Ok(text)
    }
}

/// 按空行分段、再按字符上限聚合的确定性切片器。
pub struct ParagraphChunker {
    /// 单切片字符上限
    pub max_chars: usize,
}

impl Default for ParagraphChunker {
    fn default() -> Self {
        Self {
            max_chars: CHUNK_MAX_CHARS,
        }
    }
}

impl KbChunker for ParagraphChunker {
    fn chunk(&self, text: &str) -> Vec<KbChunkDraft> {
        let max = self.max_chars.max(1);
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut pieces: Vec<String> = Vec::new();
        for paragraph in normalized.split("\n\n") {
            let trimmed = paragraph.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut buffer = String::new();
            let mut length = 0usize;
            for ch in trimmed.chars() {
                buffer.push(ch);
                length += 1;
                if length >= max {
                    pieces.push(std::mem::take(&mut buffer));
                    length = 0;
                }
            }
            if !buffer.is_empty() {
                pieces.push(buffer);
            }
        }

        let mut chunks: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut current_chars = 0usize;
        for piece in pieces {
            let piece_chars = piece.chars().count();
            if current_chars > 0 && current_chars + piece_chars + 1 > max {
                chunks.push(std::mem::take(&mut current));
                current_chars = 0;
            }
            if current_chars > 0 {
                current.push('\n');
                current_chars += 1;
            }
            current.push_str(&piece);
            current_chars += piece_chars;
        }
        if !current.is_empty() {
            chunks.push(current);
        }

        chunks
            .into_iter()
            .enumerate()
            .map(|(index, content)| KbChunkDraft {
                seq: i32::try_from(index + 1).unwrap_or(i32::MAX),
                token_count: i32::try_from(estimate_text_tokens(&content)).unwrap_or(i32::MAX),
                content,
            })
            .collect()
    }
}

/// 由文件名 / MIME 推断 v1 支持的文档类型。
pub fn infer_doc_type(name: &str, mime: Option<&str>) -> Option<&'static str> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some("md" | "markdown") => return Some("markdown"),
        Some("txt" | "text" | "log") => return Some("text"),
        _ => {}
    }
    let mime = mime?.split(';').next().unwrap_or_default().trim();
    let mime = mime.to_ascii_lowercase();
    if mime == "text/markdown" {
        Some("markdown")
    } else if mime.starts_with("text/") {
        Some("text")
    } else {
        None
    }
}

/// 文件内容读取端口：worker 通过它拿到哈希与字节，测试可注入假实现。
#[async_trait]
pub trait KbFileContent: Send + Sync {
    /// 读取文件内容。
    async fn read(&self, file_id: i64) -> anyhow::Result<KbFileContentData>;
}

/// 文件内容与内容哈希。
#[derive(Debug, Clone)]
pub struct KbFileContentData {
    /// sys_file 中记录的内容哈希
    pub content_hash: String,
    /// 原始字节
    pub bytes: Vec<u8>,
}

#[async_trait]
impl KbFileContent for FileService<'_> {
    async fn read(&self, file_id: i64) -> anyhow::Result<KbFileContentData> {
        let (record, bytes) = self
            .content(file_id)
            .await
            .map_err(|error| anyhow::anyhow!("{}", error.message()))?;
        Ok(KbFileContentData {
            content_hash: record.content_hash,
            bytes,
        })
    }
}

/// 文档摄取服务：解析、切片并回写文档状态。
pub struct KnowledgeIngestService<'a> {
    knowledge: &'a dyn KnowledgeRepository,
    content: &'a dyn KbFileContent,
    parser: &'a dyn KbParser,
    chunker: &'a dyn KbChunker,
}

impl<'a> KnowledgeIngestService<'a> {
    /// 绑定仓储、内容读取与解析切片端口。
    pub fn new(
        knowledge: &'a dyn KnowledgeRepository,
        content: &'a dyn KbFileContent,
        parser: &'a dyn KbParser,
        chunker: &'a dyn KbChunker,
    ) -> Self {
        Self {
            knowledge,
            content,
            parser,
            chunker,
        }
    }

    /// 处理一篇文档：解析文件、替换切片、标记已索引。
    ///
    /// 返回 `(space_id, folder_id)`，供调用方触发目录概要编译。
    pub async fn process_document(&self, doc_id: i64) -> anyhow::Result<(i64, i64)> {
        let document = self
            .knowledge
            .find_document_by_id(doc_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("文档不存在或已删除"))?;
        self.knowledge.set_document_status(doc_id, 1, None).await?;

        let file_id = document
            .file_id
            .ok_or_else(|| anyhow::anyhow!("文档未关联文件，v1 仅支持上传文件入库"))?;
        let data = self.content.read(file_id).await?;
        let text = self
            .parser
            .parse(&document.doc_type, &data.bytes)
            .map_err(anyhow::Error::msg)?;
        let chunks = self.chunker.chunk(&text);
        if chunks.len() > MAX_CHUNKS_PER_DOC {
            anyhow::bail!("文档切片数超过上限 {}，请拆分后再上传", MAX_CHUNKS_PER_DOC);
        }
        self.knowledge
            .replace_chunks(document.space_id, doc_id, &chunks)
            .await?;
        self.knowledge
            .set_document_indexed(
                doc_id,
                Some(&data.content_hash),
                i32::try_from(chunks.len()).unwrap_or(i32::MAX),
            )
            .await?;
        Ok((document.space_id, document.folder_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_markdown_and_text_only() {
        let parser = MarkdownTextParser;
        assert!(parser.supports("markdown"));
        assert!(parser.supports("TXT"));
        assert!(!parser.supports("pdf"));

        let text = parser.parse("markdown", "你好\n世界".as_bytes()).unwrap();
        assert_eq!(text, "你好\n世界");
        assert!(parser.parse("pdf", b"x").is_err());
    }

    #[test]
    fn infers_doc_type_from_name_and_mime() {
        assert_eq!(infer_doc_type("手册.md", None), Some("markdown"));
        assert_eq!(infer_doc_type("notes.MARKDOWN", None), Some("markdown"));
        assert_eq!(infer_doc_type("日志.log", None), Some("text"));
        assert_eq!(infer_doc_type("无扩展名", Some("text/plain")), Some("text"));
        assert_eq!(infer_doc_type("数据.json", Some("application/json")), None);
    }

    #[test]
    fn chunks_keep_order_and_respect_limit() {
        let chunker = ParagraphChunker { max_chars: 10 };
        let text = "第一段内容比较长\n\n第二段\n\n第三段内容";
        let chunks = chunker.chunk(text);
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].seq, 1);
        assert!(chunks.windows(2).all(|pair| pair[1].seq == pair[0].seq + 1));
        assert!(
            chunks
                .iter()
                .all(|chunk| chunk.content.chars().count() <= 10)
        );
        assert!(chunks.iter().all(|chunk| chunk.token_count >= 0));
    }

    #[test]
    fn chunks_are_stable_across_runs() {
        let chunker = ParagraphChunker::default();
        let text = "A".repeat(2000);
        let first = chunker.chunk(&text);
        let second = chunker.chunk(&text);
        assert_eq!(first, second, "同一输入必须得到相同切片");
    }

    #[test]
    fn empty_text_produces_no_chunks() {
        let chunker = ParagraphChunker::default();
        assert!(chunker.chunk(" \n\n \r\n ").is_empty());
    }
}
