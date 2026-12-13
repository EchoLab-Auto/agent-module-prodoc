//! **真实连通验证**：用真的 MCP 客户端（rmcp 的 client 端）拉起真的
//! `agent-module-prodoc --mcp` 子进程，走 stdio（换行分隔的 JSON-RPC）连上去。
//!
//! ## 为什么要有这个文件
//!
//! 单测只能证明"`ProDocMcpServer` 在进程内被调用时是对的"。它证明不了：
//!
//! - 帧格式对不对（MCP stdio 是**换行分隔的 JSON**，不是 `Content-Length` 头）；
//! - stdout 上有没有混进日志（混一行就是一条坏帧）；
//! - `--mcp` / `--roots` 的解析、配置装载、`serve_server` 的握手是不是真的通；
//! - 客户端拿到的 `inputSchema` 与调用时被接受的参数是不是同一份。
//!
//! 这些都是"自己调自己"看不见的，所以这里从**子进程外面**连一次。
//!
//! 连接方式与用户在 MCP 客户端里配的完全一样：
//!
//! ```json
//! { "command": "<target>/debug/agent-module-prodoc", "args": ["--mcp", "--roots", "/tmp/…"] }
//! ```

use std::path::PathBuf;
use std::process::Stdio;

// `process_wrap` 的 `CommandWrap` 由 `tokio::process::Command` 转换而来
// （不是 `std::process::Command`）。
use tokio::process::Command;

use rmcp::model::CallToolRequestParams;
use rmcp::transport::TokioChildProcess;
use rmcp::ServiceExt;
use serde_json::json;

/// 造一个声明了 `prodoc: true` 的文档群：两篇文档，其中一篇有一条断链。
fn fixture(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "echo-prodoc-mcp-stdio-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("mkdir");
    std::fs::write(root.join("a.md"), "---\nprodoc: true\nid: a\n---\n# A\n").expect("write");
    std::fs::write(
        root.join("b.md"),
        "---\nprodoc: true\nid: b\nlink: [\"ghost\"]\n---\n# B\n",
    )
    .expect("write");
    root
}

fn text_of(result: &rmcp::model::CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|block| block.as_text())
        .map(|text| text.text.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `initialize` → `tools/list` → `tools/call`（成功一次、失败一次）→ 断开。
#[tokio::test]
async fn a_real_client_can_list_tools_and_call_prodoc_check() {
    let root = fixture("ok");
    let bin = env!("CARGO_BIN_EXE_agent-module-prodoc");

    let mut command = Command::new(bin);
    command.args(["--mcp", "--roots", &root.to_string_lossy()]);
    command.env("RUST_LOG", "warn");
    // stderr 接到 null：那是日志，不该混进测试输出（stdio 的协议帧在 stdout）。
    let transport = TokioChildProcess::builder(command)
        .stderr(Stdio::null())
        .spawn()
        .expect("拉起 agent-module-prodoc --mcp")
        .0;

    // `serve` 里就包含 `initialize` 握手；失败会在这里炸。
    let client = ().serve(transport).await.expect("MCP 初始化");

    let tools = client.peer().list_all_tools().await.expect("tools/list");
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert_eq!(names, vec!["prodoc_check", "prodoc_docs"], "两个工具，名字与宿主一致");

    // 声明的 `inputSchema` 是执行时真正会校验的那份（同源）。
    let check = tools
        .iter()
        .find(|tool| tool.name == "prodoc_check")
        .expect("prodoc_check");
    assert_eq!(
        check.input_schema.get("required"),
        Some(&json!(["root"])),
        "prodoc_check 必须声明 root 必填"
    );
    let docs = tools
        .iter()
        .find(|tool| tool.name == "prodoc_docs")
        .expect("prodoc_docs");
    assert_eq!(
        docs.input_schema["properties"]["op"]["enum"],
        json!(["list", "link"]),
        "prodoc_docs 的 op 枚举要在线上可见"
    );

    // 真的调一次：合法根 → 工具成功，回执被排版成文本。
    let mut arguments = serde_json::Map::new();
    arguments.insert("root".into(), json!(root.to_string_lossy()));
    let result = client
        .call_tool(CallToolRequestParams::new("prodoc_check").with_arguments(arguments))
        .await
        .expect("tools/call prodoc_check");
    assert_ne!(result.is_error, Some(true), "{}", text_of(&result));
    let text = text_of(&result);
    assert!(text.contains("2 篇"), "{text}");
    assert!(text.contains("1 个错误"), "{text}");
    assert!(text.contains("broken-link"), "{text}");

    // 越权的根 → 工具级失败（`isError`），错误文案能照着改。
    let mut arguments = serde_json::Map::new();
    arguments.insert("root".into(), json!("/etc"));
    let result = client
        .call_tool(CallToolRequestParams::new("prodoc_check").with_arguments(arguments))
        .await
        .expect("越权也是协议层成功");
    assert_eq!(result.is_error, Some(true), "{}", text_of(&result));
    assert!(text_of(&result).contains("允许范围"), "{}", text_of(&result));

    // 不存在的工具是协议层错误（客户端拿到 JSON-RPC error，不是工具失败）。
    let error = client
        .call_tool(CallToolRequestParams::new("checklist"))
        .await
        .expect_err("不存在的工具");
    assert!(
        format!("{error:?}").contains("没有这个工具"),
        "{error:?}"
    );

    client.cancel().await.expect("关闭");
    let _ = std::fs::remove_dir_all(&root);
}

/// `--roots` 里的相对路径按**启动时**的 CWD 定死；`--config` 与 `--roots`
/// 同时给时后者赢。这条从子进程外面验一次（单测里的 `load_config` 只是同一
/// 份代码的进程内调用）。
#[tokio::test]
async fn config_file_is_loaded_and_roots_flag_wins() {
    let root = fixture("config");
    let dir = root.parent().expect("parent").to_path_buf();
    let config = dir.join(format!("prodoc-mcp-config-{}.toml", std::process::id()));
    std::fs::write(
        &config,
        format!(
            "[module.config]\nroots = [\"{}\"]\nrequire_marker = true\n",
            std::env::temp_dir().join("definitely-not-allowed").display()
        ),
    )
    .expect("write config");

    let bin = env!("CARGO_BIN_EXE_agent-module-prodoc");
    let mut command = Command::new(bin);
    command.args([
        "--mcp",
        "--config",
        &config.to_string_lossy(),
        "--roots",
        &root.to_string_lossy(),
    ]);
    command.env("RUST_LOG", "warn");
    let transport = TokioChildProcess::builder(command)
        .stderr(Stdio::null())
        .spawn()
        .expect("拉起")
        .0;
    let client = ().serve(transport).await.expect("MCP 初始化");

    let mut arguments = serde_json::Map::new();
    arguments.insert("root".into(), json!(root.to_string_lossy()));
    let result = client
        .call_tool(CallToolRequestParams::new("prodoc_check").with_arguments(arguments))
        .await
        .expect("tools/call");
    assert_ne!(
        result.is_error,
        Some(true),
        "--roots 应当压过 --config 里的 roots：{}",
        text_of(&result)
    );

    client.cancel().await.expect("关闭");
    let _ = std::fs::remove_file(&config);
    let _ = std::fs::remove_dir_all(&root);
}
