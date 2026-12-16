//! Hong Kong weather API: HKO open data → canonical model → Bonjourr format
//! and MCP tools. Pure logic lives here so it can be tested natively; the
//! Cloudflare Worker glue is in `worker_app` and builds only for wasm32.

pub mod auth;
pub mod bonjourr;
pub mod hko;
pub mod mcp;
pub mod model;
pub mod sun;

#[cfg(target_arch = "wasm32")]
mod worker_app;
