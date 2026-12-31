---
prodoc: true
id: host
title: 宿主接线
---

# 宿主接线

2026-12 起本模块以**进程外（stdio）形态**接入 Core：`modules.toml` 里 `kind = "stdio"`
的外部条目，按帧协议（`echo-module-sdk` 的 `serve_stdio`）握手。进程内内置形态（git 依赖
编进 Core、`builtin_modules.rs` 的 `push_module`）不再需要。

## 1. 二进制

```bash
cargo build --release
# modules.toml 的 command 指向它（部署时复制到 Core 的 modules 目录）
target/release/agent-module-prodoc
```

不带参数即以宿主帧协议启动（配置由 `Hello.config` 下发，即 `[module.config]`）。
`--mcp` 是另一个形态（给 MCP 客户端）。

## 2. 配置

```toml
[[module]]
id = "echo-agent.prodoc"
kind = "stdio"
name = "ProDoc 文档群"
enabled = true
command = "/root/.local/libexec/echo-agent-core/modules/agent-module-prodoc/agent-module-prodoc"

[module.config]
# 空 = 只允许 HOME。不配这一项等于给面板开了一个「读全盘 .md」的口子。
roots = ["/root/work/agent-module-prodoc"]
```

`roots` 的语义与沙箱细节见 [配置与沙箱](./config.md)。

## 3. 能力交付（协议贡献）

进程外形态没有 `Ctx` 服务表，三样东西改走协议贡献（`src/serve.rs`）：

| 能力 | 贡献 |
|---|---|
| 8 条方法（`RequestProDocBundle` 等） | `Contribution::Command`，面板经 `InvokeModuleOp` 调用 |
| 技能 `prodoc-format` | `CapabilityDecl::Skill`（`echo-agent.capability`） |
| 面板 UI bundle | `Contribution::Custom` 的 `panel_ui` 分类 |

## 4. 面板扩展

```bash
cd panel-ui && npx vite build
# 把 dist/ 同步到面板的 panel-extensions/echo-agent.prodoc/
```

## 5. 工具经 MCP 暴露（另一形态）

模型侧的两个工具**通过 Core 的 `echo-agent.mcp` 客户端模块接入**（不是 Core 内的转发壳）：

```toml
# modules.toml —— Core 的 MCP 客户端里加一条 server
[[module.config.servers]]
name = "prodoc"
command = "/root/.local/libexec/echo-agent-core/modules/agent-module-prodoc/agent-module-prodoc"
args = ["--mcp", "--config", "/root/.config/echo-agent-core/modules.toml"]
```

- **工具名**：`mcp__prodoc__prodoc_check` / `mcp__prodoc__prodoc_docs`（`mcp__<server>__<tool>`，
  server 名就是上面 `name` 的值）；面板工具页里归在包 `mcp:prodoc` 下；
- **`--config` 指向 Core 的 `modules.toml`**：白名单直接复用 `echo-agent.prodoc` 那段
  `[module.config]` 的 `roots`，不用抄两遍（见 [配置与沙箱](./config.md)）；不给 `--config`
  时也可以用 `--roots a,b` 代替；
- **改完 server 配置**：面板「设置 → 模块 → 重载模块配置」（`ReloadModules`）即可对账，
  不必重启 Core；新 server 的工具表在握手后进入每个人格的工具表；
- **参数与描述**同宿主工具一份：`tool_schema::CHECK` / `DOCS`（`inputSchema` 由它生成，
  命令侧的 `ToolSpec::validate` 也用它）；
- **回执**仍是 `check::CheckReceipt`，排版在模块侧（`mcp_server.rs` 的 `render_*`）。

宿主的转发壳（`agent-module-loop` 的 `agent/prodoc_tool.rs`）已删除——两个名字并存会让
模型看到两套同义工具，选哪个都说不清。

## 面板扩展

```bash
PANEL_UI_EXTENSIONS="/path/to/agent-module-workspace/panel-ui:/path/to/agent-module-prodoc/panel-ui" \
  bash ~/.local/libexec/echo-agent-panel/update.sh --source /path/to/EchoAgentPanel
```

装好后 `~/.local/state/echo-agent-panel/ui-extensions` 会记住这份清单，后续更新自动沿用。
2026-11 起面板也可以在运行期从 Core 的动态注册表拿到 bundle（`echo-agent.panel-ui.list`），
不再强依赖构建期清单——两条路都指向 `panel-extensions/echo-agent.prodoc/index.js`。

## 部署后自检

1. `modules.toml` 里 `enabled = true`，启动日志有 `prodoc 模块已挂载`（带 roots 数与上限）
2. 面板「文档」入口列出预期文档群（`prodoc.roots` 事件）
3. 打开本仓 `document/` 能看到 14 个框；`mcp__prodoc__prodoc_check` 无 error
4. 未声明 `prodoc: true` 的目录被拒绝，且错误文案里带字段名
