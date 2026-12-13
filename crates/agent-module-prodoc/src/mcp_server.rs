//! MCP server 形态：把 ProDoc 的文档图能力按 **Model Context Protocol** 暴露出去。
//!
//! # 为什么再做一个形态
//!
//! ProDoc 此前只有两种装配：
//!
//! | 形态 | 入口 | 谁用 |
//! |---|---|---|
//! | 进程内模块 | `lib.rs` 的 `mount` | Core 的 builtin 模块目录 |
//! | 宿主工具转发壳 | Core 侧 `agent-module-loop` 的 `prodoc_tool.rs` | 模型在对话里调用 |
//!
//! 两者共用 [`commands::handle`]，业务一行没复制。这份是第三种装配：**同一份
//! 业务逻辑，说的是 MCP**。意义不在"自己能多跑一种协议"，而在**换一个客户端
//! 也能用**：Claude Desktop、Cursor、任何 MCP 客户端都能连上来查同一棵文档目录。
//!
//! # 零业务复制
//!
//! 工具名 → 命令名 → 业务的路径只有一条：
//!
//! ```text
//! prodoc_check ──tool_schema::CHECK.command──▶ ProDocCheck ──▶ commands::pro_check
//! prodoc_docs  ──tool_schema::DOCS.command───▶ ProDocDocs  ──▶ commands::pro_docs
//! ```
//!
//! 本文件只做三件事：声明工具（名字/描述/`inputSchema` 全来自 `tool_schema`）、
//! 注入会话键、把回执排版成文本。检查与清单的判定一条都不在这里。
//!
//! # 工具级失败走 `isError`，不是 JSON-RPC error
//!
//! 与 MCP 的约定一致：工具说"我失败了"，客户端把内容展示给模型，模型据此换
//! 参数重试。用协议错误会让它变成"调用没发生"——模型只会看到一次传输故障。
//!
//! # 事件广播：不发，且这不是遗漏
//!
//! 宿主形态下 `ModuleState` 挂着 `EventSink`，检查报告会同时推一条
//! `prodoc.report` 给面板（文档图与错误条实时更新）。MCP 形态没有这个通道，
//! **而它也不需要第二个通道**：
//!
//! - `prodoc_check` 的回执**就是完整报告**（`check::CheckReceipt`：统计 + 逐条
//!   问题），见 `commands::pro_check` 的注释「回执带完整报告：面板走事件，而
//!   工具代理拿的是回执」。MCP 这边拿到的是同一份回执，排版后交给模型即可。
//! - 其余事件（`prodoc.bundle` / `prodoc.roots` / `prodoc.dirs` / 写回执）都服务
//!   于**面板 UI**，MCP 里没有面板；MCP 的 `notifications/*` 是"客户端要不要订阅"
//!   的事，把这些面板事件硬塞进去只会让客户端收到一堆它无法呈现的消息。
//!
//! 一句话：事件通道是"给面板的第二份数据"，MCP 的第一份数据（回执）本来就是全的。
//!
//! # 为什么没有 `--session`
//!
//! 清单模块的 MCP 形态有 `--session`，因为它的 store 按会话分区（`<data_dir>/
//! <key>.json`）。ProDoc **无状态**——文档群每次请求都从磁盘重新读，`ModuleState`
//! 里只有一个 `Config`。这里照抄一个不起作用的会话键，只会让人以为连接之间
//! 有隔离。真要引入会话语义（比如按会话缓存扫描结果），那时再加。
//!
//! 同理不发 MCP 的 `notifications/*`：宿主形态靠事件推送给面板（"第二份数据"），
//! 而 MCP 的回执本来就是全的。

use std::sync::Arc;

use rmcp::handler::server::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ListToolsResult,
    PaginatedRequestParams, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::ErrorData as McpError;
use serde_json::{json, Map, Value};

use crate::check::CheckReceipt;
use crate::commands::{self, LIST_LIMIT};
use crate::tool_schema::{self, ToolSpec};
use crate::ModuleState;

/// MCP 形态的 ProDoc server。
pub struct ProDocMcpServer {
    /// 模块状态（配置 + 事件出口）。MCP 形态不注入事件出口，`emit_*` 静默丢弃。
    state: Arc<ModuleState>,
}

impl ProDocMcpServer {
    pub fn new(state: Arc<ModuleState>) -> Self {
        Self { state }
    }

    /// 工具声明（name / description / parameters 全部来自 `tool_schema`）。
    ///
    /// 走 JSON 反序列化构造：`rmcp::model::Tool` 是 `#[non_exhaustive]`（SDK 会
    /// 加字段），结构体字面量在跨版本时直接编译失败。走一遍线格式顺带证明
    /// "声明能原样上线"。
    pub fn declaration(spec: &ToolSpec) -> Tool {
        serde_json::from_value(json!({
            "name": spec.tool,
            "description": spec.description,
            "inputSchema": spec.input_schema(),
        }))
        .expect("prodoc 的工具声明是合法的 MCP Tool")
    }

    /// 跑一次工具——`call_tool` 与单测共用这一条路径。
    ///
    /// 返回的 `Err` 只表示**协议层**的问题（没有这个工具 / 命令没被认领）；
    /// 工具自己失败（根不在白名单、不是文档群、`op` 写错……）走
    /// `Ok(result)` + `is_error = Some(true)`。
    pub async fn invoke(
        &self,
        name: &str,
        arguments: Map<String, Value>,
    ) -> Result<CallToolResult, McpError> {
        let Some(spec) = tool_schema::by_tool(name) else {
            return Err(McpError::invalid_params(
                format!("没有这个工具：{name}（本 server 只提供 prodoc_check / prodoc_docs）"),
                None,
            ));
        };
        // 不清洗、不注入：`team_id` 由调用方自己给（不给就按缺省处理，
        // `commands::handle` 对 `None` 是正常的——它只影响事件推送的目标，
        // 而 MCP 形态没有事件出口）。
        let payload = Value::Object(arguments);
        let outcome = commands::handle(&self.state, spec.command, payload)
            .await
            // `tool_schema` 里的命令名来自 `commands::CHECK_COMMAND` /
            // `DOCS_COMMAND`，两头同一个常量，正常不可能走到这里。
            .ok_or_else(|| {
                McpError::internal_error(
                    format!("命令 {} 没有被 prodoc 模块认领", spec.command),
                    None,
                )
            })?;
        let (text, is_error) = match outcome {
            Ok(value) => (render(spec, &value), false),
            Err(error) => (error, true),
        };
        // `CallToolResult` 也是 `#[non_exhaustive]`（SDK 会加字段），同样走线格式
        // 构造而不是结构体字面量 + 字段赋值。
        let mut body = json!({
            "content": [{ "type": "text", "text": text }],
        });
        if is_error {
            body["isError"] = json!(true);
        }
        serde_json::from_value(body).map_err(|error| {
            McpError::internal_error(format!("工具结果无法序列化成 MCP 响应：{error}"), None)
        })
    }
}

impl ServerHandler for ProDocMcpServer {
    fn get_info(&self) -> ServerConfig {
        // 同样走反序列化：`InitializeResult` 系列是 `#[non_exhaustive]`。
        // 只声明 `tools` 能力——工具集是静态的（不声明 `list_changed`），也不
        // 提供 resources / prompts。
        let config = self.state.config();
        let roots = commands::effective_roots(&config);
        serde_json::from_value(json!({
            "protocolVersion": rmcp::model::ProtocolVersion::default(),
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "agent-module-prodoc",
                "title": "ProDoc 文档群",
                "version": env!("CARGO_PKG_VERSION"),
                "description": format!(
                    "ProDoc 文档群（允许的文档根：{}）",
                    crate::cli::describe_roots(&roots)
                ),
            },
            "instructions": format!(
                "两个只读工具：prodoc_check 检查一棵 Markdown 目录的文档图（断链/自连/重复 id/环/孤立…），\
prodoc_docs 列文档或取某篇的「点一下在图里定位」链接。\
root 必须是绝对路径且落在允许的文档根内——当前允许：{}。\
文档群目录里至少一篇文档的参数区要写 `prodoc: true`，否则会被当成「不是文档群」拒绝。",
                crate::cli::describe_roots(&roots)
            ),
        }))
        .expect("prodoc server 的 info 是合法的 InitializeResult")
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        // 同样走反序列化（`ListToolsResult` 也是 `#[non_exhaustive]`）。
        // 工具集是静态的：`tool_schema::TOOLS` 就是全部，不做分页。
        let tools: Vec<Tool> = tool_schema::TOOLS
            .iter()
            .map(|spec| Self::declaration(spec))
            .collect();
        serde_json::from_value(json!({ "tools": tools })).map_err(|error| {
            McpError::internal_error(format!("工具清单无法序列化成 MCP 响应：{error}"), None)
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let result = self
            .invoke(&request.name, request.arguments.unwrap_or_default())
            .await?;
        Ok(CallToolResponse::Complete(result))
    }
}

/// 把命令回执排版成给模型看的文本。
///
/// 排版**不是**业务判定：统计与逐条问题都来自回执本身（`CheckReceipt` /
/// `prodoc_docs` 的 JSON），这里只决定"先说什么、后说什么"。
fn render(spec: &ToolSpec, value: &Value) -> String {
    match spec.command {
        commands::CHECK_COMMAND => render_check(value),
        commands::DOCS_COMMAND => render_docs(value),
        // 不认识的命令：原样给 JSON，别把回执吞掉。
        _ => serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()),
    }
}

fn render_check(value: &Value) -> String {
    let Ok(receipt) = serde_json::from_value::<CheckReceipt>(value.clone()) else {
        return serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
    };
    let mut text = format!(
        "{}：{} 篇 · {} 条连线 · {} 个错误 / {} 条警告",
        receipt.root, receipt.documents, receipt.relations, receipt.errors, receipt.warnings
    );
    if receipt.errors > 0 {
        text.push_str(&format!(
            "\n结论：有 {} 个错误需要修（断链 / 自连 / 重复 id 之类），{} 条警告不阻塞。",
            receipt.errors, receipt.warnings
        ));
    } else {
        text.push_str(&format!(
            "\n结论：没有错误级问题（{} 条警告）。",
            receipt.warnings
        ));
    }
    if receipt.issues.is_empty() {
        text.push_str("\n没有发现任何问题。");
        return text;
    }
    for issue in &receipt.issues {
        let file = issue
            .file
            .as_deref()
            .map(|file| format!("（{file}）"))
            .unwrap_or_default();
        text.push_str(&format!(
            "\n[{}] {}：{}{}",
            issue.level, issue.rule, issue.message, file
        ));
    }
    text
}

fn render_docs(value: &Value) -> String {
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    match value.get("op").and_then(Value::as_str) {
        Some("link") => {
            // 链接**第一行**、原样：用户把它贴进回复，点了才会跳到那篇文档。
            // 后面两行是给模型确认"点的是哪一篇"的，不参与复制。
            format!(
                "{}\n\n{}（{}）",
                text("link"),
                text("title"),
                text("path")
            )
        }
        _ => {
            let total = value.get("total").and_then(Value::as_u64).unwrap_or(0);
            let matched = value.get("matched").and_then(Value::as_u64).unwrap_or(0);
            let mut out = format!("文档群 {}：共 {total} 篇", text("root"));
            if let Some(query) = value.get("query").and_then(Value::as_str) {
                out.push_str(&format!("（过滤词「{query}」命中 {matched} 篇）"));
            }
            let documents = value
                .get("documents")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for document in &documents {
                let path = document.get("path").and_then(Value::as_str).unwrap_or("?");
                let title = document.get("title").and_then(Value::as_str).unwrap_or("");
                out.push_str(&format!("\n- {path} — {title}"));
            }
            if value
                .get("truncated")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                out.push_str(&format!(
                    "\n（只列了前 {LIST_LIMIT} 篇：用 query 缩小范围）"
                ));
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use std::path::{Path, PathBuf};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "echo-prodoc-mcp-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("a.md"),
            "---\nprodoc: true\nid: a\n---\n# A\n",
        )
        .expect("seed");
        dir
    }

    fn state_with(root: &Path) -> Arc<ModuleState> {
        Arc::new(ModuleState::new(Config {
            roots: vec![root.to_string_lossy().into_owned()],
            ..Config::default()
        }))
    }

    fn text_of(result: &CallToolResult) -> String {
        result
            .content
            .iter()
            .filter_map(|block| block.as_text().map(|text| text.text.clone()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// ②工具声明与校验同源：`tools/list` 下发的 `inputSchema` 就是 `validate`
    /// 用的那份（同一个 `tool_schema` 条目生成的，不是手抄的第二份 JSON）。
    #[test]
    fn declaration_and_validation_come_from_one_schema() {
        for spec in tool_schema::TOOLS {
            let declared = serde_json::to_value(ProDocMcpServer::declaration(spec))
                .expect("声明应当能序列化");
            assert_eq!(declared["name"], spec.tool);
            assert_eq!(declared["description"], spec.description);
            assert_eq!(
                declared["inputSchema"],
                spec.input_schema(),
                "{} 的声明必须就是校验那份 schema",
                spec.tool
            );
        }
        // 名字与宿主工具一致（用户不用记两套）。
        let names: Vec<&str> = tool_schema::TOOLS.iter().map(|spec| spec.tool).collect();
        assert_eq!(names, vec!["prodoc_check", "prodoc_docs"]);
    }

    /// ③`team_id` 缺失不崩：MCP 没有团队概念，`handle()` 取不到就按 `None` 走。
    #[tokio::test]
    async fn check_without_team_id_works() {
        let dir = temp_dir("no-team");
        let server = ProDocMcpServer::new(state_with(&dir));
        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(dir.to_string_lossy()));

        let result = server
            .invoke("prodoc_check", arguments)
            .await
            .expect("check 是协议层成功");
        assert_ne!(result.is_error, Some(true), "缺 team_id 不该失败");
        let text = text_of(&result);
        assert!(text.contains("篇"), "{text}");
        assert!(text.contains("0 个错误"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 调用方给的 `team_id` 原样透传（不是被启动参数覆盖，也不是被丢掉）。
    ///
    /// MCP 形态没有事件出口，所以这条要靠挂一个 sink 才看得见——但断言的是
    /// **载荷原样到达**，而不是"某个注入逻辑存在"。
    #[tokio::test]
    async fn caller_team_id_is_passed_through() {
        let dir = temp_dir("team");
        let state = state_with(&dir);
        let seen: Arc<std::sync::Mutex<Vec<Value>>> = Arc::default();
        let sink = seen.clone();
        state.set_event_sink(Arc::new(move |event| {
            if event.name == crate::events::REPORT {
                sink.lock().unwrap().push(event.payload.clone());
            }
        }));
        let server = ProDocMcpServer::new(state);
        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(dir.to_string_lossy()));
        arguments.insert("team_id".into(), json!("work"));
        server.invoke("prodoc_check", arguments).await.expect("check");

        let reports = seen.lock().unwrap();
        assert_eq!(reports.len(), 1, "应当推了一条报告事件");
        assert_eq!(reports[0]["team_id"], "work");
        drop(reports);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 工具级失败走 `isError`（不是 JSON-RPC error）：根越权时模型要能看到
    /// "为什么被拒"并改参数。
    #[tokio::test]
    async fn tool_failure_sets_iserror_with_the_reason() {
        let dir = temp_dir("escape");
        let outside = std::env::temp_dir().join(format!(
            "echo-prodoc-mcp-outside-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&outside).expect("mkdir");
        let server = ProDocMcpServer::new(state_with(&dir));
        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(outside.to_string_lossy()));

        let result = server
            .invoke("prodoc_check", arguments)
            .await
            .expect("协议层仍然成功");
        assert_eq!(result.is_error, Some(true), "越权应当是工具级失败");
        let text = text_of(&result);
        assert!(text.contains("允许范围"), "{text}");
        let _ = std::fs::remove_dir_all(&outside);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 没这个工具是**协议层**错误（调用方根本不存在的工具，不是工具失败）。
    #[tokio::test]
    async fn unknown_tool_is_a_protocol_error() {
        let dir = temp_dir("unknown");
        let server = ProDocMcpServer::new(state_with(&dir));
        let error = server
            .invoke("checklist", Map::new())
            .await
            .expect_err("不存在的工具");
        assert!(error.message.contains("没有这个工具"), "{error:?}");
        assert!(error.message.contains("prodoc_check"), "{error:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `prodoc_docs` 的两种排版：`link` 第一行必须是那条**原样**的 Markdown 链接
    /// （SKILL 要求原样贴进回复），`list` 是逐行清单。
    #[tokio::test]
    async fn docs_renders_link_first_and_lists_documents() {
        let dir = temp_dir("docs");
        std::fs::write(
            dir.join("b.md"),
            "---\nprodoc: true\nid: b\n---\n# B 篇\n",
        )
        .expect("seed");
        let server = ProDocMcpServer::new(state_with(&dir));

        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(dir.to_string_lossy()));
        arguments.insert("op".into(), json!("link"));
        arguments.insert("path".into(), json!("b.md"));
        let result = server.invoke("prodoc_docs", arguments).await.expect("docs");
        assert_ne!(result.is_error, Some(true), "{}", text_of(&result));
        let text = text_of(&result);
        let first = text.lines().next().unwrap_or_default();
        assert!(first.starts_with('['), "第一行应当就是链接：{text}");
        assert!(first.ends_with(".md)"), "链接必须以 .md 结尾：{first}");
        assert!(first.contains("#prodoc/"), "{first}");

        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(dir.to_string_lossy()));
        let result = server.invoke("prodoc_docs", arguments).await.expect("list");
        let text = text_of(&result);
        assert!(text.contains("a.md") && text.contains("b.md"), "{text}");
    }

    /// 参数错误按 **schema 的中文文案**回到模型面前（同源校验的直接证据）。
    #[tokio::test]
    async fn parameter_errors_follow_the_schema_wording() {
        let dir = temp_dir("params");
        let server = ProDocMcpServer::new(state_with(&dir));

        let result = server.invoke("prodoc_docs", Map::new()).await.expect("called");
        assert_eq!(result.is_error, Some(true));
        assert!(text_of(&result).contains("ProDocDocs 缺少 root"), "{}", text_of(&result));

        let mut arguments = Map::new();
        arguments.insert("root".into(), json!(dir.to_string_lossy()));
        arguments.insert("op".into(), json!("bogus"));
        let result = server.invoke("prodoc_docs", arguments).await.expect("called");
        assert_eq!(result.is_error, Some(true));
        assert!(
            text_of(&result).contains("op 只能是 list 或 link"),
            "{}",
            text_of(&result)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
