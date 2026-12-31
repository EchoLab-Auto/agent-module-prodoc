//! 进程外形态入口：把 ProDoc 模块打成**独立产物**（`serve_stdio`）。
//!
//! 与 `lib.rs` 的 `module()` 分工：那是**进程内**装配（`BuiltinModule`，
//! 编译进 Core 二进制）；这里是**协议侧**入口（`ModuleHandler`，宿主经
//! `Invoke` 调用）。两者共用同一份 [`ModuleState`] / `commands::handle` /
//! 扫描与写盘实现，业务逻辑一行都没复制。
//!
//! ## 能力怎么交付
//!
//! 进程内形态借 `MountContext::service` 找宿主接缝（`skill_registrar`、
//! `panel_ui` 注册表）；进程外形态没有 `Ctx` 服务表，三样东西改走协议贡献：
//!
//! | 能力 | 协议贡献 |
//! |---|---|---|
//! | 命令域（8 条方法） | [`Contribution::Command`]，经 `InvokeModuleOp` 调用 |
//! | 技能 `prodoc-format` | [`CapabilityDecl::Skill`]（`echo-agent.capability`） |
//! | 面板 UI bundle | [`Contribution::Custom`] 的 `panel_ui` 分类 |
//!
//! 事件仍走 `ModuleState::emit_event`：`on_ready` 里把 `HostClient` 装成
//! 事件出口，`Emit` 经宿主转成 `BackendEvent::ModuleEvent` 推给面板——
//! 名字与载荷与进程内形态完全一致（`prodoc.bundle` / `prodoc.error` …）。
//!
//! ## 配置
//!
//! `Hello.config`（即 `modules.toml` 的 `[module.config]`）与进程内
//! `MountContext::config` 是同一份形状：`roots` / `require_marker` / 上限
//! 等键原样反序列化为 [`Config`]。解析失败不挡启动（与进程内同款取舍），
//! 记 warn 后按缺省值继续。

use std::sync::Arc;

use echo_defs::capability::{CapabilityDecl, SkillDecl, CAPABILITY_KIND};
use echo_module_sdk::echo_module_api::{CommandContribution, Contribution, ModuleManifestClaim};
use echo_module_sdk::{async_trait, HostClient, InvokeOutcome, InvokeRequest, ModuleHandler};
use serde_json::Value;

use crate::commands::COMMANDS;
use crate::{Config, ModuleState, MODULE_ID, SKILL_MARKDOWN};

/// 进程外形态的来源标签。
///
/// `module.toml` 是随源码分发的清单；打成独立二进制后来源变了——面板分组
/// 读这个字段，继续用 `inner` 会让人以为它随 Core 发布。
pub const EXTERNAL_TAG: &str = "outside";

/// 本模块面板 UI bundle 的站点相对路径（固定，不带 hash）。
///
/// 与进程内形态的 `PANEL_UI_BUNDLE` 同值：面板按固定路径 `import()`，
/// 名字一变就失联。
pub const PANEL_UI_BUNDLE: &str = "panel-extensions/echo-agent.prodoc/index.js";

/// 面板 UI 的 `kind` 与 SDK 版本来自契约 crate（与宿主共用同一条常量）。
pub use echo_defs::panel_ui::{PANEL_UI_CONTRIBUTION_KIND, PANEL_UI_SDK_VERSION};

/// 技能名（`skills/prodoc-format/SKILL.md`，frontmatter 里的 `name`）。
pub const SKILL_NAME: &str = "prodoc-format";

/// 协议侧 ProDoc 模块。
pub struct ProdocModule {
    /// 运行期状态：配置 + 事件出口。`on_ready` 把 `HostClient` 装成事件出口。
    state: Arc<ModuleState>,
}

impl ProdocModule {
    /// 以缺省配置构造（`configure` 会在握手后按 `[module.config]` 覆盖）。
    pub fn new() -> Self {
        Self {
            state: Arc::new(ModuleState::default()),
        }
    }

    /// 当前运行期状态（测试用）。
    pub fn state(&self) -> Arc<ModuleState> {
        Arc::clone(&self.state)
    }
}

impl Default for ProdocModule {
    fn default() -> Self {
        Self::new()
    }
}

/// 把 `Hello.config` 解析成 [`Config`]：缺省 / 解析失败都退回缺省值。
///
/// 与进程内 `mount` 闭包的取舍一致：配置写错不该让模块起不来——文档能力
/// 本身仍可用，缺的只是那里写的那几项（`roots` 为空时发现范围回退 HOME）。
fn parse_config(config: &Value) -> Config {
    if config.is_null() {
        return Config::default();
    }
    match serde_json::from_value::<Config>(config.clone()) {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!(
                module = MODULE_ID,
                %error,
                "prodoc 模块配置解析失败，按缺省上限继续"
            );
            Config::default()
        }
    }
}

#[async_trait]
impl ModuleHandler for ProdocModule {
    /// 接收宿主下发配置：`[module.config] roots` 等决定扫描范围与上限。
    async fn configure(&self, config: Value) -> Result<(), String> {
        let config = parse_config(&config);
        tracing::info!(
            module = MODULE_ID,
            roots = config.roots.len(),
            max_files = config.max_files,
            "prodoc 模块配置已加载（进程外形态）"
        );
        self.state.set_config(config);
        Ok(())
    }

    /// 自述身份：与源码清单 `module.toml` 同源，来源标签强制 `outside`
    /// （同一个 id 的进程内形态由 Core 的目录声明，不由这里自述）。
    fn manifest_claim(&self) -> Option<ModuleManifestClaim> {
        let manifest = crate::manifest(env!("CARGO_PKG_VERSION"));
        Some(
            ModuleManifestClaim::new(manifest.id, manifest.kind)
                .with_name(manifest.name)
                .with_version(manifest.version)
                .with_description(manifest.description)
                .with_tag(EXTERNAL_TAG)
                .with_author(manifest.author),
        )
    }

    /// 交付宿主句柄：把 `HostClient` 装成事件出口，此后 `emit_event` 走 `Emit`。
    async fn on_ready(&self, host: HostClient) {
        let emit_host = host.clone();
        self.state.set_event_sink(Arc::new(move |event| {
            // 宿主按 handle 的 module id 归属，不需要事件里再带一遍。
            let _ = emit_host.emit(event.name, event.payload);
        }));
    }

    fn contributions(&self) -> Vec<Contribution> {
        let mut contributions = Vec::new();

        // ── 技能 `prodoc-format`（正文是权威，名字作 frontmatter 缺省兜底）──
        let skill = SkillDecl::new(SKILL_MARKDOWN, SKILL_NAME);
        contributions.push(Contribution::Custom {
            kind: CAPABILITY_KIND.to_string(),
            name: SKILL_NAME.to_string(),
            payload: echo_defs::capability::encode(&[CapabilityDecl::Skill(skill)]),
        });

        // ── 命令域：8 条方法，面板经 `InvokeModuleOp` 点名调用 ──
        for name in COMMANDS {
            contributions.push(Contribution::Command(CommandContribution {
                name: name.to_string(),
                description: String::new(),
            }));
        }

        // ── 面板 UI 贡献（`panel_ui` 分类）──
        let ui = echo_defs::panel_ui::PanelUiContribution {
            id: MODULE_ID.to_string(),
            name: "文档群".to_string(),
            bundle: PANEL_UI_BUNDLE.to_string(),
            sdk_version: PANEL_UI_SDK_VERSION.to_string(),
        };
        contributions.push(Contribution::Custom {
            kind: PANEL_UI_CONTRIBUTION_KIND.to_string(),
            name: ui.id.clone(),
            payload: ui.to_payload(),
        });

        contributions
    }

    async fn invoke(&self, req: InvokeRequest) -> InvokeOutcome {
        let name = req.contribution.as_str();
        if !COMMANDS.contains(&name) {
            return InvokeOutcome::Error {
                code: "unknown_contribution".to_string(),
                message: format!("no such contribution: {name}"),
            };
        }
        match crate::commands::handle(&self.state, name, req.payload).await {
            Some(Ok(data)) => InvokeOutcome::data(data),
            Some(Err(message)) => InvokeOutcome::Error {
                code: "prodoc_failed".to_string(),
                message,
            },
            None => InvokeOutcome::Error {
                code: "unknown_contribution".to_string(),
                message: format!("no such contribution: {name}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_claim_marks_the_binary_as_external() {
        let module = ProdocModule::new();
        let claim = module.manifest_claim().expect("claim");
        assert_eq!(claim.id, MODULE_ID);
        assert_eq!(claim.kind, "tool");
        assert_eq!(claim.tag, EXTERNAL_TAG);
        assert_eq!(EXTERNAL_TAG, "outside");
    }

    #[test]
    fn contributions_cover_commands_skill_and_panel_ui() {
        let module = ProdocModule::new();
        let contributions = module.contributions();

        let commands: Vec<&str> = contributions
            .iter()
            .filter_map(|c| match c {
                Contribution::Command(command) => Some(command.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(commands, COMMANDS);

        let kinds: Vec<&str> = contributions
            .iter()
            .filter_map(|c| match c {
                Contribution::Custom { kind, .. } => Some(kind.as_str()),
                _ => None,
            })
            .collect();
        assert!(kinds.contains(&CAPABILITY_KIND));
        assert!(kinds.contains(&PANEL_UI_CONTRIBUTION_KIND));

        let ui = contributions.iter().find_map(|c| match c {
            Contribution::Custom {
                kind,
                name,
                payload,
            } if kind == PANEL_UI_CONTRIBUTION_KIND => Some(
                echo_defs::panel_ui::PanelUiContribution::from_payload(name, payload),
            ),
            _ => None,
        });
        let ui = ui.expect("panel_ui 贡献");
        assert_eq!(ui.id, MODULE_ID);
        assert_eq!(ui.bundle, PANEL_UI_BUNDLE);
    }

    #[tokio::test]
    async fn configure_applies_roots_from_hello_config() {
        let module = ProdocModule::new();
        module
            .configure(serde_json::json!({
                "roots": ["/srv/docs", "/home/me/wiki"],
                "require_marker": false
            }))
            .await
            .expect("合法配置不该被拒绝");
        let loaded = module.state().config();
        assert_eq!(loaded.roots, vec!["/srv/docs", "/home/me/wiki"]);
        assert!(!loaded.require_marker);
        // 解析失败退回缺省（不挡启动）。
        let fallback = parse_config(&serde_json::json!({"max_file": 10}));
        assert!(fallback.roots.is_empty());
        assert!(fallback.require_marker);
        // 空 / null 配置也是缺省。
        assert!(parse_config(&Value::Null).roots.is_empty());
    }

    #[tokio::test]
    async fn invoke_declares_unknown_contribution() {
        let module = ProdocModule::new();
        let outcome = module
            .invoke(InvokeRequest {
                call_id: "c1".to_string(),
                contribution: "NoSuchMethod".to_string(),
                ctx: Default::default(),
                payload: Value::Null,
            })
            .await;
        assert!(matches!(
            outcome,
            InvokeOutcome::Error { ref code, .. } if code == "unknown_contribution"
        ));
    }
}
