//! `agent-module-prodoc` —— MCP server 形态的独立产物。
//!
//! ```text
//! agent-module-prodoc --mcp [--config <path>] [--roots <a,b>]
//! ```
//!
//! 拉起方式（Claude Desktop / Cursor 之类 MCP 客户端的 `mcpServers` 条目同形）：
//!
//! ```json
//! {
//!   "mcpServers": {
//!     "prodoc": {
//!       "command": "/path/to/agent-module-prodoc",
//!       "args": ["--mcp", "--roots", "/srv/docs,/home/me/wiki"]
//!     }
//!   }
//! }
//! ```
//!
//! ## 为什么没有宿主帧协议那条路
//!
//! ProDoc 的进程内形态是 Core 的 **builtin 模块**（`agent_module_prodoc::module`
//! 编进 Core，`modules.toml` 里 `kind = "builtin"`），不需要另起进程。这个二进制
//! 因此只提供一个形态：`--mcp`。不给 `--mcp` 时打用法并**以非零码退出**——比
//! "看起来启动了但什么都不做"诚实。
//!
//! ## stdout 是协议通道
//!
//! 日志一律走 stderr（`tracing_subscriber` 的 writer 显式指定）：stdout 上混进
//! 一行日志就是一条损坏的 JSON-RPC 帧。

use std::sync::Arc;

use agent_module_prodoc::cli;
use agent_module_prodoc::mcp_server::ProDocMcpServer;
use agent_module_prodoc::ModuleState;

#[tokio::main]
async fn main() {
    // 初始化日志：stderr 独占，stdout 留给协议帧。
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            // `--help` 走同一条出口：它也不是错误，但没有"继续启动"这回事。
            eprintln!("{message}");
            std::process::exit(2);
        }
    };

    if !options.mcp {
        eprintln!("本二进制只提供 MCP server 形态，请加 --mcp。\n\n{}", cli::USAGE);
        std::process::exit(2);
    }

    // 配置读不懂就不启动：先给你一个明确的失败，而不是一个"工具在、但每次调用
    // 都说根不在白名单里"的 server。
    let config = match cli::load_config(&options) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };

    // 把生效沙箱喊出来：空 roots 会回退 HOME（模块语义），那是个宽范围，
    // 启动日志是唯一能让人当场发现"我忘了写 --roots"的地方。
    let roots = agent_module_prodoc::commands::effective_roots(&config);
    tracing::info!(
        roots = %cli::describe_roots(&roots),
        "prodoc MCP server 启动（stdio）"
    );
    if config.roots.is_empty() {
        tracing::warn!(
            roots = %cli::describe_roots(&roots),
            "没有给 --roots / --config：白名单为空，按模块语义回退 HOME；要收紧请用 --roots"
        );
    }

    let state = Arc::new(ModuleState::new(config));
    let server = ProDocMcpServer::new(state);
    let service = match rmcp::serve_server(server, rmcp::transport::stdio()).await {
        Ok(service) => service,
        Err(error) => {
            tracing::error!(%error, "MCP 初始化失败");
            std::process::exit(1);
        }
    };
    // `waiting()` 等到客户端断开或收到关闭；返回即退出。
    match service.waiting().await {
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "MCP 连接异常结束"),
    }
}
