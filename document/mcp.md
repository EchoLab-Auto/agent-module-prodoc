---
prodoc: true
id: mcp
title: MCP 服务形态
---

# MCP 服务形态

> **定位**：同一个 crate 的第三种装配——`agent-module-prodoc --mcp` 是一个 stdio 的 MCP
> server，让 Claude Desktop / Cursor 这类客户端也能查同一棵文档目录。读者：要把 ProDoc 接进
> MCP 客户端的人，以及维护这条入口的人。宿主形态见 [命令契约](./commands.md)，交付物清单
> 见 [交付形态](./deliver.md)。

## 为什么再做一个形态

ProDoc 此前只有一种装配：进程内模块（`lib.rs` 的 `mount`，Core 的 builtin 目录）。工具
曾由 Core 侧的转发壳（`agent-module-loop` 的 `prodoc_tool.rs`）暴露，现在**改由 MCP 这一
条路提供**：Core 的 `echo-agent.mcp` 客户端模块拉起 `agent-module-prodoc --mcp`，工具名变成
`mcp__prodoc__prodoc_check` / `mcp__prodoc__prodoc_docs`。

价值不在"多跑一种协议"，而在**换一个客户端也能用**：Claude Desktop、Cursor、任何 MCP
客户端都能连上来查同一棵文档目录。

它复用同一条链路：工具名 → 命令名 → 业务（`prodoc_check` → `ProDocCheck` →
`commands::pro_check`；`prodoc_docs` → `ProDocDocs` → `commands::pro_docs`）。

## 启动

```bash
agent-module-prodoc --mcp [--config <path>] [--roots <a,b>]
```

| 参数 | 作用 |
|---|---|
| `--mcp` | 以 MCP server 形态启动（stdio，换行分隔的 JSON-RPC） |
| `--config <path>` | 模块配置（TOML）：整个 `modules.toml`（按 id 取 `[module.config]`）、单独一段 `[module.config]`、或裸配置表三种形状都认 |
| `--roots <a,b>` | 文档根白名单（逗号分隔，可重复给）；给了就压过 `--config` 的 `roots` |

MCP 客户端里的配置同形（`mcpServers` 条目：`command` + `args`）。

- **不给 `--mcp`**：本二进制以宿主帧协议启动（`modules.toml` 的 `kind = "stdio"` 条目默认用法），
  打用法并**以非零码退出**；
- **参数拼错**（如 `--rotos`）直接报错——被静默忽略的结果是"白名单没生效、回退 HOME"；
- **`--roots` 里的目录不存在**也直接拒绝启动：白名单全失效会退化成空，而空 `roots` 的语义
  是回退 `HOME`，那正好是"我要收紧"变成"开到最大"；
- 两个都不给时用 `Config::default()`（`roots` 为空 → 模块语义回退 `HOME`），启动日志会
  用 warn 喊出来——刻意不另定一套缺省，否则同一个模块"怎么启动"决定了"能读哪里"。

配置字段与沙箱语义见 [配置与沙箱](./config.md)。白名单里的相对路径按启动时的 CWD 固定成
绝对路径：MCP 客户端的工作目录不可控。

## 在 Core 里接入

Core 的 `modules.toml` 里给 `echo-agent.mcp` 加一条 server：

```toml
[[module.config.servers]]
name = "prodoc"
command = "<...>/modules/agent-module-prodoc/agent-module-prodoc"
args = ["--mcp", "--config", "<...>/modules.toml"]
```

`--config` 指向同一份 `modules.toml`：白名单直接复用 `echo-agent.prodoc` 那段
`[module.config]` 的 `roots`（一处配置，两种用途）。改完在面板点「重载模块配置」
（`ReloadModules`）即可，工具会以 `mcp__prodoc__prodoc_check` / `mcp__prodoc__prodoc_docs`
进入工具表；面板工具页里归在包 `mcp:prodoc` 下。宿主侧不再有转发壳。

## 工具

`tools/list` 只声明两个工具，声明（名字 / 描述 / `inputSchema`）全部来自
`tool_schema::CHECK` / `tool_schema::DOCS`——与宿主工具同名、同一句话，也与命令侧校验
**同一份**（`commands::handle` 认领这两个命令时先跑 `ToolSpec::validate`）：

| 工具 | 命令 | 参数 |
|---|---|---|
| `prodoc_check` | `ProDocCheck` | `root`（必填） |
| `prodoc_docs` | `ProDocDocs` | `root`（必填）、`op`（`list`/`link`，缺省 `list`）、`query`、`path`（`op=link` 必填）、`label` |

`inputSchema` 由 `ToolSpec::input_schema` 生成（`type` / `properties` / `required` / `enum` /
`default`，`op=link` → `path` 必填写成 `if/then`）。不写 `additionalProperties: false`——
载荷里允许 schema 之外的字段。

## 失败与边界

- **工具级失败走 `isError`**，不是 JSON-RPC 协议错误：模型要的是"按它的话说，工具失败了"，
  换成协议错误会变成"调用没发生"；
- 没有这个工具 → 协议层 `invalid_params`；
- **不发事件**：宿主形态的 `prodoc.bundle` / `prodoc.report` 等是给面板的"第二份数据"；
  MCP 没有面板，`prodoc_check` 的回执本身就是完整报告（`CheckReceipt`），排版后交给模型即可；
- **没有 `--session`**：清单模块的 MCP 形态有会话键，因为它的 store 按会话分区；ProDoc
  无状态——每次请求都从磁盘重新读，`ModuleState` 里只有一个 `Config`；
- **stdout 是协议通道**：日志一律走 stderr（`tracing-subscriber` 的 writer 显式指定），
  混进一行日志就是一条损坏的 JSON-RPC 帧。

## 验证

`tests/mcp_stdio.rs` 用真的 MCP 客户端（`rmcp` 的 client 端）拉起真的 `--mcp` 子进程走 stdio
——单测只能证明"进程内调用是对的"，证明不了帧格式、stdout 有没有混日志、`--roots` /
`--config` 的解析与握手。两条用例：`a_real_client_can_list_tools_and_call_prodoc_check`、
`config_file_is_loaded_and_roots_flag_wins`。

```bash
cargo test -p agent-module-prodoc --test mcp_stdio
```
