//! `agent-module-prodoc` —— ProDoc 模块的独立产物入口。
//!
//! 两种形态，同一份二进制（与 checklist 同款取舍：拆两个二进制会让"我改的
//! 是哪一份"变成必须回答的问题，参数切换让实现只可能有一份）：
//!
//! ```text
//! agent-module-prodoc                          # 宿主帧协议（modules.toml 的 kind = "stdio" 条目）
//! agent-module-prodoc --mcp [--config <path>] [--roots <a,b>]   # MCP server（给 MCP 客户端用）
//! ```
//!
//! 宿主经 `modules.toml` 的 `kind = "stdio"` 条目拉起时不带参数——默认就是
//! 宿主帧协议（`serve_stdio`），配置由 `Hello.config` 下发（`[module.config]`
//! 的 `roots` 等键与进程内形态同一份形状）。
//!
//! MCP 形态（`--mcp`）是给 Claude Desktop / Cursor 之类 MCP 客户端的
//! `mcpServers` 条目用的，与宿主形态共用一个二进制：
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
//! ## stdout 是协议通道
//!
//! 日志一律走 stderr（`tracing_subscriber` 的 writer 显式指定）：stdout 上混进
//! 一行日志就是一条损坏的协议帧。

use std::sync::Arc;

use agent_module_prodoc::cli;
use agent_module_prodoc::mcp_server::ProDocMcpServer;
use agent_module_prodoc::serve::ProdocModule;
use agent_module_prodoc::ModuleState;
use echo_module_sdk::serve_stdio;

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

    if options.mcp {
        run_mcp(&options).await;
        return;
    }

    tracing::info!(
        module = agent_module_prodoc::MODULE_ID,
        "prodoc module starting (standalone, host stdio protocol)"
    );
    if let Err(error) = serve_stdio(ProdocModule::new()).await {
        tracing::error!(%error, "prodoc module exited with an error");
        std::process::exit(1);
    }
}

/// MCP server 形态（`--mcp`）：白名单来自 `--roots` / `--config`，与宿主形态
/// 共用 `ModuleState` 与同一份命令实现（`mcp_server.rs` 只是另一层运输）。
async fn run_mcp(options: &cli::Options) {
    // 配置读不懂就不启动：先给你一个明确的失败，而不是一个"工具在、但每次调用
    // 都说根不在白名单里"的 server。
    let config = match cli::load_config(options) {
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
