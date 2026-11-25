//! LLM 服务编排：上下文装配（`chat`）与 run 循环骨架（`runner`）。
//!
//! 依赖方向：`service::ws` → `service::llm` → `domain::llm`；
//! runner 只产出 [`runner::RunEvent`]，由传输层决定如何下发。

pub mod chat;
pub mod memory;
pub mod policy;
pub mod runner;
pub mod tool_bridge;
pub mod worker;
