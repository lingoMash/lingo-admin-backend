//! 知识摄取：Markdown/TXT 解析、稳定切片与文档处理。
//!
//! 边界：
//! - 解析与切片是纯函数端口；PDF / DOCX / XLSX 由解析器注册表扩展；
//! - 任务只处理已关联 `sys_file` 的文档；外部来源在 v1 不支持；
//! - 切片按字符上限切分并保留段落边界，重复摄取得到相同序号与内容。

use async_trait::async_trait;

use crate::config::KbQuotaConfig;
use crate::domain::KnowledgeRepository;
use crate::domain::knowledge::{KbChunkDraft, KbChunker, KbEmbedder, KbParser};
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
                "Markdown 解析器仅支持 Markdown / TXT，收到 {doc_type}"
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
                embedding: None,
                embedding_model: None,
                embedding_dimension: None,
            })
            .collect()
    }
}

/// 是否属于已注册的解析器类型。
pub fn is_supported_doc_type(doc_type: &str) -> bool {
    matches!(
        doc_type.trim().to_ascii_lowercase().as_str(),
        "markdown" | "md" | "text" | "txt" | "pdf" | "docx" | "xlsx"
    )
}

/// 由文件名 / MIME 推断支持的文档类型。
pub fn infer_doc_type(name: &str, mime: Option<&str>) -> Option<&'static str> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    match ext.as_deref() {
        Some("md" | "markdown") => return Some("markdown"),
        Some("txt" | "text" | "log") => return Some("text"),
        Some("pdf") => return Some("pdf"),
        Some("docx") => return Some("docx"),
        Some("xlsx") => return Some("xlsx"),
        _ => {}
    }
    let mime = mime?.split(';').next().unwrap_or_default().trim();
    let mime = mime.to_ascii_lowercase();
    if mime == "text/markdown" {
        Some("markdown")
    } else if mime.starts_with("text/") {
        Some("text")
    } else if mime == "application/pdf" {
        Some("pdf")
    } else if mime == "application/vnd.openxmlformats-officedocument.wordprocessingml.document" {
        Some("docx")
    } else if mime == "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" {
        Some("xlsx")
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
    /// 文本嵌入；未启用时为 None，只写关键词索引
    embedder: Option<&'a dyn KbEmbedder>,
    /// 空间资源配额：0 表示不限
    quota: KbQuotaConfig,
}

impl<'a> KnowledgeIngestService<'a> {
    /// 绑定仓储、内容读取、解析切片与可选嵌入端口。
    pub fn new(
        knowledge: &'a dyn KnowledgeRepository,
        content: &'a dyn KbFileContent,
        parser: &'a dyn KbParser,
        chunker: &'a dyn KbChunker,
        embedder: Option<&'a dyn KbEmbedder>,
        quota: KbQuotaConfig,
    ) -> Self {
        Self {
            knowledge,
            content,
            parser,
            chunker,
            embedder,
            quota,
        }
    }

    /// 为切片附加向量：失败只告警，文档仍以关键词可检索。
    async fn attach_embeddings(&self, doc_id: i64, chunks: &mut [KbChunkDraft]) {
        let Some(embedder) = self.embedder else {
            return;
        };
        if chunks.is_empty() {
            return;
        }
        let texts: Vec<String> = chunks.iter().map(|chunk| chunk.content.clone()).collect();
        let vectors = match embedder.embed(&texts).await {
            Ok(vectors) => vectors,
            Err(error) => {
                tracing::warn!(doc_id, %error, "文档嵌入失败，降级为关键词检索");
                return;
            }
        };
        if vectors.len() != chunks.len() {
            tracing::warn!(
                doc_id,
                expected = chunks.len(),
                actual = vectors.len(),
                "嵌入条数与切片数不一致，降级为关键词检索"
            );
            return;
        }
        let dimension = embedder.dimension();
        let model = embedder.model().to_string();
        let dimension = i32::try_from(dimension).ok();
        for (chunk, vector) in chunks.iter_mut().zip(vectors) {
            if dimension.is_none() || vector.len() != embedder.dimension() {
                tracing::warn!(
                    doc_id,
                    chunk_seq = chunk.seq,
                    expected = embedder.dimension(),
                    actual = vector.len(),
                    "嵌入维度不一致，降级为关键词检索"
                );
                return;
            }
            chunk.embedding = Some(vector);
            chunk.embedding_model = Some(model.clone());
            chunk.embedding_dimension = dimension;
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
        let mut chunks = self.chunker.chunk(&text);
        if chunks.len() > MAX_CHUNKS_PER_DOC {
            anyhow::bail!("文档切片数超过上限 {}，请拆分后再上传", MAX_CHUNKS_PER_DOC);
        }
        if self.quota.max_chunks_per_space > 0 {
            let existing = self
                .knowledge
                .count_chunks_in_space(document.space_id, Some(doc_id))
                .await?;
            let total = existing.saturating_add(i64::try_from(chunks.len()).unwrap_or(i64::MAX));
            if total > self.quota.max_chunks_per_space {
                anyhow::bail!(
                    "空间切片数量达到上限 {}，请删除旧文档后重试",
                    self.quota.max_chunks_per_space
                );
            }
        }
        self.attach_embeddings(doc_id, &mut chunks).await;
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
        assert_eq!(infer_doc_type("说明.pdf", None), Some("pdf"));
        assert_eq!(infer_doc_type("规范.DOCX", None), Some("docx"));
        assert_eq!(infer_doc_type("台账.xlsx", None), Some("xlsx"));
        assert_eq!(
            infer_doc_type("无扩展名", Some("application/pdf")),
            Some("pdf")
        );
        assert_eq!(infer_doc_type("数据.json", Some("application/json")), None);
        assert!(is_supported_doc_type("PDF"));
        assert!(!is_supported_doc_type("png"));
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
