//! LLM 服务编排：run 装配（`assembly`）、上下文装配（`context`）、会话编排（`conversation`）
//! 与 run 循环骨架（`runner`）。
//!
//! 依赖方向：`service::ws` → `service::llm` → `domain::llm`；
//! runner 只产出 [`runner::RunEvent`]，由传输层决定如何下发。

pub mod agent;
pub mod assembly;
pub mod chat;
pub mod context;
pub mod conversation;
pub mod eval;
pub mod memory;
pub mod policy;
pub mod quota;
pub mod rag;
pub mod router;
pub mod runner;
pub mod summary;
pub mod tool_bridge;
pub mod worker;
