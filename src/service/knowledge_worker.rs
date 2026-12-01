//! 知识库异步任务 worker：领取摄取 / 编译任务并回写状态。
//!
//! 单 worker 顺序处理，任务表即队列；租约与重试由仓储层保证，
//! 多实例部署时 `FOR UPDATE SKIP LOCKED` 自动分摊。

use std::time::Duration;

use crate::domain::{KB_JOB_COMPILE, KB_JOB_INGEST, KB_JOB_REINDEX, KbIngestJob};
use crate::service::file::FileService;
use crate::service::knowledge_compile::KnowledgeCompileService;
use crate::service::knowledge_ingest::{KnowledgeIngestService, ParagraphChunker};
use crate::service::knowledge_parsers::DocumentParser;
use crate::state::AppState;

/// 空队列轮询间隔。
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// 启动知识库任务 worker；随进程生命周期运行。
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(POLL_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match state.repos.knowledge.recover_expired_jobs().await {
                Ok(0) => {}
                Ok(count) => tracing::warn!(count, "知识库任务租约过期，已重新排队"),
                Err(error) => tracing::warn!(%error, "知识库任务租约回收失败"),
            }
            loop {
                match state.repos.knowledge.claim_job().await {
                    Ok(Some(job)) => process(&state, job).await,
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!(%error, "知识库任务领取失败");
                        break;
                    }
                }
            }
        }
    });
}

/// 执行单个任务并写入终态。
async fn process(state: &AppState, job: KbIngestJob) {
    let result = match job.job_type.as_str() {
        KB_JOB_COMPILE => process_compile(state, &job).await,
        KB_JOB_INGEST | KB_JOB_REINDEX => process_ingest(state, &job).await,
        other => Err(anyhow::anyhow!("未知知识库任务类型 {other}")),
    };

    let finish = match &result {
        Ok(()) => state.repos.knowledge.finish_job(job.id, true, None).await,
        Err(error) => {
            state
                .repos
                .knowledge
                .finish_job(job.id, false, Some(&error.to_string()))
                .await
        }
    };
    match finish {
        Ok(Some(done)) => tracing::info!(
            job_id = done.id,
            job_type = %done.job_type,
            status = done.status,
            attempt = done.attempt,
            "知识库任务结束"
        ),
        Ok(None) => tracing::warn!(job_id = job.id, "知识库任务结束状态未更新"),
        Err(error) => tracing::warn!(job_id = job.id, %error, "知识库任务结束状态写入失败"),
    }
    if let Err(error) = result {
        tracing::warn!(job_id = job.id, job_type = %job.job_type, %error, "知识库任务失败");
    }
}

/// 摄取 / 重建：解析文件、替换切片，成功后触发目录概要编译。
async fn process_ingest(state: &AppState, job: &KbIngestJob) -> anyhow::Result<()> {
    let doc_id = job
        .doc_id
        .ok_or_else(|| anyhow::anyhow!("摄取任务缺少文档 id"))?;
    let file_service = FileService::new(
        state.repos.files.as_ref(),
        state.repos.storages.as_ref(),
        state.repos.tools.as_ref(),
        state.repos.file_refs.as_ref(),
        state.storage_policy.as_ref(),
    );
    let parser = DocumentParser;
    let chunker = ParagraphChunker::default();
    let ingest = KnowledgeIngestService::new(
        state.repos.knowledge.as_ref(),
        &file_service,
        &parser,
        &chunker,
        state.kb_embedder.as_deref(),
        state.config.kb.quota.clone(),
    );

    match ingest.process_document(doc_id).await {
        Ok((_space_id, folder_id)) => {
            // 编译失败不回滚摄取结果：文档已可检索，概要由编译任务重试
            if let Err(error) = state
                .repos
                .knowledge
                .enqueue_job(None, Some(folder_id), KB_JOB_COMPILE)
                .await
            {
                tracing::warn!(doc_id, folder_id, %error, "触发目录概要编译失败");
            }
            Ok(())
        }
        Err(error) => {
            let message = error.to_string();
            if let Err(write_error) = state
                .repos
                .knowledge
                .set_document_status(doc_id, 3, Some(&message))
                .await
            {
                tracing::warn!(doc_id, %write_error, "回写文档失败状态失败");
            }
            Err(error)
        }
    }
}

/// 编译目录概要。
async fn process_compile(state: &AppState, job: &KbIngestJob) -> anyhow::Result<()> {
    let folder_id = job
        .folder_id
        .ok_or_else(|| anyhow::anyhow!("编译任务缺少目录 id"))?;
    let compile = KnowledgeCompileService::new(state.repos.knowledge.as_ref());
    compile
        .compile(folder_id, state.llm.clone())
        .await
        .map(|_| ())
}
