//! 两个对外工具（`prodoc_check` / `prodoc_docs`）的参数声明——**一份，两处用**。
//!
//! ## 为什么要有这个模块
//!
//! 这两个工具此前只存在于宿主（`agent-module-loop` 的转发壳）与 SKILL 的正文里：
//! 参数名写在提示词、写在宿主工具注册、写在 `commands.rs` 的 `payload.get(..)`
//! 里，三处各自一份字面量。加 MCP 形态时如果**再手写一份 `inputSchema`**，就变
//! 成四处——「声明说 path 可选、执行时说缺少 path」这类漂移不会编译失败，只会
//! 在用户那里表现成"照提示词传了参数却被拒"。
//!
//! 所以这里定义 [`ToolSpec`] / [`ParamSpec`]：MCP 的 `inputSchema` 由它生成
//! （[`ToolSpec::input_schema`]），命令侧的校验也由它执行
//! （[`ToolSpec::validate`]，`commands::handle` 认领这两个命令时**先**跑它）。
//! 工具名 ↔ 命令名的对应关系同样在这里，一处。
//!
//! ## 校验的宽松处（都是有意的）
//!
//! - **不认识的字段放行**：MCP 形态会往载荷里注入 `team_id`，宿主也会带自己的
//!   字段；把它们当错误会让两种形态互相打架。
//! - **空串视同缺省**：`op: ""` 等价于不传（旧行为），枚举校验只查非空值。
//! - **不做跨字段的强约束**：`path` 在 `op=link` 时必填，这一条用
//!   [`Required::When`] 同时写进 JSON Schema 的 `if/then` 与 [`ToolSpec::validate`]
//!   ——两处来自同一个字段，不是两份规则。

use serde_json::{json, Map, Value};

use crate::commands::{CHECK_COMMAND, DOCS_COMMAND};

/// 参数取值的判别（只覆盖这两个工具用得到的几种）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    /// 任意字符串。
    Str,
    /// 只能是这几个字符串之一（空串按"没传"处理，见模块文档）。
    Enum(&'static [&'static str]),
}

/// 参数何时必填。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    /// 永远可选。
    No,
    /// 永远必填。
    Yes,
    /// 当另一个参数等于某值时必填（`op=link` → `path`）。
    When(&'static str, &'static str),
}

/// 一个参数的声明。
///
/// 字段都取 `&'static str`：两个工具的声明是编译期常量，没有运行期组装的需要。
#[derive(Debug, Clone, Copy)]
pub struct ParamSpec {
    /// 载荷里的键名。
    pub name: &'static str,
    /// 取值的判别。
    pub kind: ParamKind,
    /// 写进 `inputSchema` 的说明（也是给人看的唯一一份参数文档）。
    pub description: &'static str,
    /// 缺省值（只影响 `inputSchema` 的 `default`；行为上的缺省由命令自己决定）。
    pub default: Option<&'static str>,
    /// 何时必填。
    pub required: Required,
}

impl ParamSpec {
    /// 这个参数此刻是否必填。
    fn required_in(&self, payload: &Value) -> bool {
        match self.required {
            Required::No => false,
            Required::Yes => true,
            Required::When(field, value) => payload
                .get(field)
                .and_then(Value::as_str)
                .map(str::trim)
                .is_some_and(|actual| actual == value),
        }
    }

    /// 单参数的 JSON Schema 片段。
    fn schema(&self) -> Value {
        let mut object = Map::new();
        object.insert("type".into(), json!("string"));
        if let ParamKind::Enum(values) = self.kind {
            object.insert("enum".into(), json!(values));
        }
        object.insert("description".into(), json!(self.description));
        if let Some(default) = self.default {
            object.insert("default".into(), json!(default));
        }
        Value::Object(object)
    }
}

/// 一个对外工具的完整声明：MCP 工具名 + 它分发到的模块命令 + 参数表。
#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    /// MCP 工具名（与宿主里的工具名**逐字相同**，用户不用记两套）。
    pub tool: &'static str,
    /// 模块命令名（`commands::handle` 认领的名字）。
    pub command: &'static str,
    /// 工具描述（与宿主工具同一句话——同一个能力，不该有两种说法）。
    pub description: &'static str,
    /// 参数表（声明与校验的**唯一**来源）。
    pub params: &'static [ParamSpec],
}

impl ToolSpec {
    /// 按名字取一个参数声明（不存在 = 调用方写错了字段名）。
    pub fn param(&self, name: &str) -> Option<&'static ParamSpec> {
        self.params.iter().find(|param| param.name == name)
    }

    /// 这个工具的 `inputSchema`（MCP 的 `Tool.inputSchema` 就是它）。
    ///
    /// 结构是 JSON Schema 2020-12 的常见子集：`type` / `properties` / `required`
    /// / `enum` / `default`，外加一条 `if/then` 表达 [`Required::When`]。
    /// 不写 `additionalProperties: false`——载荷里允许有 schema 之外的字段
    /// （`team_id` 是 MCP 形态自己注入的），声明成"禁止"就是一句假话。
    pub fn input_schema(&self) -> Value {
        let mut properties = Map::new();
        for param in self.params {
            properties.insert(param.name.to_string(), param.schema());
        }

        let required: Vec<Value> = self
            .params
            .iter()
            .filter(|param| param.required == Required::Yes)
            .map(|param| json!(param.name))
            .collect();

        let mut schema = Map::new();
        schema.insert("type".into(), json!("object"));
        schema.insert("properties".into(), Value::Object(properties));
        if !required.is_empty() {
            schema.insert("required".into(), Value::Array(required));
        }

        let conditions: Vec<Value> = self
            .params
            .iter()
            .filter_map(|param| match param.required {
                Required::When(field, value) => Some(json!({
                    "if": {
                        "properties": { field: { "const": value } },
                        "required": [field],
                    },
                    "then": { "required": [param.name] },
                })),
                _ => None,
            })
            .collect();
        if !conditions.is_empty() {
            schema.insert("allOf".into(), Value::Array(conditions));
        }

        Value::Object(schema)
    }

    /// 按声明校验载荷。
    ///
    /// 这是**执行侧**的那一半：`commands::pro_check` / `pro_docs` 进来先跑它，
    /// 于是"声明里能过的参数"与"执行时接受的参数"不可能各说一套。
    ///
    /// 错误文案用中文、带上**命令名与字段名**：调用方（模型或人）要能照着改，
    /// 而不是看到一句"参数不合法"。
    pub fn validate(&self, payload: &Value) -> Result<(), String> {
        let Some(object) = payload.as_object() else {
            return Err(format!(
                "{} 的载荷必须是 JSON 对象（收到 {}）",
                self.command,
                json_kind(payload)
            ));
        };
        for param in self.params {
            match object.get(param.name) {
                // `null` 与"没传"同义：MCP 客户端常把可选参数显式写成 null。
                None | Some(Value::Null) => {
                    if !param.required_in(payload) {
                        continue;
                    }
                    return Err(match param.required {
                        Required::When(field, value) => format!(
                            "{} 在 {field} = {value} 时必须给 {}",
                            self.command, param.name
                        ),
                        _ => format!("{} 缺少 {}", self.command, param.name),
                    });
                }
                Some(value) => {
                    let text = value.as_str().ok_or_else(|| {
                        format!(
                            "{} 的 {} 必须是字符串（收到 {}）",
                            self.command,
                            param.name,
                            json_kind(value)
                        )
                    })?;
                    if let ParamKind::Enum(values) = param.kind {
                        let text = text.trim();
                        // 空串 = 没传（旧行为：`op: ""` 走 list）。
                        if !text.is_empty() && !values.contains(&text) {
                            return Err(format!(
                                "{} 的 {} 只能是 {}（收到 {text}）",
                                self.command,
                                param.name,
                                values.join(" 或 ")
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// 取一个字符串参数（校验之后的取值助手）。
    ///
    /// 名字必须在本声明里：写错字段名是**代码**的错，`debug_assert` 在测试里
    /// 当场炸；发布构建退化成一个 `None`，由调用方按"缺少参数"报错。
    pub fn string<'a>(&self, payload: &'a Value, name: &str) -> Option<&'a str> {
        debug_assert!(
            self.param(name).is_some(),
            "{} 没有声明参数 {name}",
            self.command
        );
        payload.get(name).and_then(Value::as_str)
    }
}

/// JSON 值的类型名（错误文案用）。
fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "布尔值",
        Value::Number(_) => "数字",
        Value::String(_) => "字符串",
        Value::Array(_) => "数组",
        Value::Object(_) => "对象",
    }
}

/// `prodoc_check`：检查文档图结构。
///
/// 描述逐字取自宿主侧工具（同一个能力，两种装配不该有两种说法）。
pub const CHECK: ToolSpec = ToolSpec {
    tool: "prodoc_check",
    command: CHECK_COMMAND,
    description: "检查 ProDoc 文档群（一棵 Markdown 目录）的文档图：断链、连线自身、\
重复 id、循环连线、孤立文档、空正文、超长文档、缺参数区、只声明单轴坐标。\
`root` 必须是配置允许的文档根（模块 `roots`，缺省只有家目录）。\
返回按级别分组的问题清单与一句结论。",
    params: &[ParamSpec {
        name: "root",
        kind: ParamKind::Str,
        description: "文档根绝对路径（必须在模块配置的 roots 内）",
        default: None,
        required: Required::Yes,
    }],
};

/// `prodoc_docs`：列文档 / 取「点一下在图里定位」的链接。
pub const DOCS: ToolSpec = ToolSpec {
    tool: "prodoc_docs",
    command: DOCS_COMMAND,
    description: "在 ProDoc 文档群里找到一篇文档，并给出「点一下就在文档图中定位到它」的链接。\
op=list 列出文档群里的文档（可用 query 过滤），op=link 取某一篇的链接。\
返回的 link 是完整的 Markdown 链接，**原样放进回复正文**即可——\
用户点它会切到面板的「文档」视图并把这篇文档的框居中。\
root 必须是文档群根目录（与 prodoc_check 的 root 同一套白名单）。",
    params: &[
        ParamSpec {
            name: "root",
            kind: ParamKind::Str,
            description: "文档群根目录绝对路径（必须在模块配置的 roots 内）",
            default: None,
            required: Required::Yes,
        },
        ParamSpec {
            name: "op",
            kind: ParamKind::Enum(&["list", "link"]),
            description: "list 列文档（默认）；link 取某一篇的定位链接",
            default: Some("list"),
            required: Required::No,
        },
        ParamSpec {
            name: "query",
            kind: ParamKind::Str,
            description: "op=list 时的过滤词（按路径或标题包含匹配，大小写不敏感）",
            default: None,
            required: Required::No,
        },
        ParamSpec {
            name: "path",
            kind: ParamKind::Str,
            description: "文档相对路径，如 `modules/tools.md`（op=link 必填）",
            default: None,
            required: Required::When("op", "link"),
        },
        ParamSpec {
            name: "label",
            kind: ParamKind::Str,
            description: "可选：自定义链接文字（缺省用文档标题）",
            default: None,
            required: Required::No,
        },
    ],
};

/// 对外暴露的全部工具（MCP `tools/list` 的顺序就是它）。
pub const TOOLS: [&ToolSpec; 2] = [&CHECK, &DOCS];

/// 按 MCP 工具名找声明（`None` = 没有这个工具）。
pub fn by_tool(name: &str) -> Option<&'static ToolSpec> {
    TOOLS.iter().copied().find(|spec| spec.tool == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 工具名与宿主里的工具名**逐字相同**，且各自分发到自己的命令。
    ///
    /// 漂移的后果是"工具存在但永远说模块未启用"：命令名对不上，`handle()`
    /// 直接不认领。
    #[test]
    fn tool_names_and_commands_stay_wired() {
        assert_eq!(CHECK.tool, "prodoc_check");
        assert_eq!(CHECK.command, CHECK_COMMAND);
        assert_eq!(DOCS.tool, "prodoc_docs");
        assert_eq!(DOCS.command, DOCS_COMMAND);
        assert_eq!(by_tool("prodoc_check").map(|spec| spec.command), Some(CHECK_COMMAND));
        assert_eq!(by_tool("prodoc_docs").map(|spec| spec.command), Some(DOCS_COMMAND));
        assert!(by_tool("checklist").is_none(), "别的模块的工具不该被认领");
    }

    /// 声明与校验同源：**每一个**必填参数缺失都会被同一份声明拒绝。
    ///
    /// 这条测试不写死字段名，而是遍历 `params`：以后加参数忘了写校验，或
    /// 校验忘了加参数，都会在这里露出来。
    #[test]
    fn every_required_param_is_rejected_when_missing() {
        for spec in TOOLS {
            for param in spec.params {
                if param.required != Required::Yes {
                    continue;
                }
                let empty = json!({});
                let error = spec.validate(&empty).expect_err("必填参数缺失应当被拒");
                assert!(
                    error.contains(param.name),
                    "{error} 里应当点名 {}",
                    param.name
                );
                assert!(
                    error.contains(spec.command),
                    "{error} 里应当点名命令 {}",
                    spec.command
                );
            }
        }
    }

    /// 类型与枚举校验用的是同一份 `kind`。
    #[test]
    fn kind_drives_the_validation() {
        let error = DOCS
            .validate(&json!({"root": 3}))
            .expect_err("root 必须是字符串");
        assert!(error.contains("root") && error.contains("字符串"), "{error}");

        let error = DOCS
            .validate(&json!({"root": "/tmp", "op": "bogus"}))
            .expect_err("op 只认 list / link");
        assert!(error.contains("list 或 link"), "{error}");

        // 空串 = 没传（旧行为）：不该被枚举拦下。
        DOCS.validate(&json!({"root": "/tmp", "op": ""}))
            .expect("空 op 视同缺省");
        DOCS.validate(&json!({"root": "/tmp", "op": "list", "query": "x"}))
            .expect("合法载荷");
    }

    /// 条件必填（`op=link` → `path`）：schema 与 validate 来自同一个字段。
    #[test]
    fn path_is_required_only_for_link() {
        DOCS.validate(&json!({"root": "/tmp", "op": "list"}))
            .expect("list 不需要 path");
        DOCS.validate(&json!({"root": "/tmp"})).expect("缺省 op=list");

        let error = DOCS
            .validate(&json!({"root": "/tmp", "op": "link"}))
            .expect_err("link 必须给 path");
        assert!(error.contains("path"), "{error}");

        DOCS.validate(&json!({"root": "/tmp", "op": "link", "path": "a.md"}))
            .expect("给了 path 就合法");
    }

    /// `inputSchema` 的 `required` / `enum` / `if-then` 必须跟上 `params`。
    #[test]
    fn input_schema_is_generated_from_the_params() {
        let check = CHECK.input_schema();
        assert_eq!(check["type"], "object");
        assert_eq!(check["required"], json!(["root"]));
        assert_eq!(check["properties"]["root"]["type"], "string");

        let docs = DOCS.input_schema();
        assert_eq!(docs["required"], json!(["root"]), "path 是条件必填");
        assert_eq!(docs["properties"]["op"]["enum"], json!(["list", "link"]));
        assert_eq!(docs["properties"]["op"]["default"], "list");
        let condition = &docs["allOf"][0];
        assert_eq!(condition["if"]["properties"]["op"]["const"], "link");
        assert_eq!(condition["then"]["required"], json!(["path"]));

        // 参数表里的每个名字都要出现在 properties 里（反之亦然）。
        for spec in TOOLS {
            let schema = spec.input_schema();
            let declared: Vec<&String> = schema["properties"]
                .as_object()
                .expect("properties")
                .keys()
                .collect();
            let expected: Vec<String> = spec
                .params
                .iter()
                .map(|param| param.name.to_string())
                .collect();
            assert_eq!(
                declared.len(),
                expected.len(),
                "{} 的 properties 数与 params 数不一致",
                spec.tool
            );
            for name in expected {
                assert!(
                    schema["properties"].get(&name).is_some(),
                    "{} 的 properties 缺 {name}",
                    spec.tool
                );
            }
        }
    }

    /// 不认识的字段放行：MCP 形态会注入 `team_id`，宿主也会带自己的字段。
    #[test]
    fn unknown_fields_are_tolerated() {
        DOCS.validate(&json!({"root": "/tmp", "team_id": "t", "whatever": 1}))
            .expect("多余字段不该被拒");
    }

    /// 载荷不是对象时给一句能看懂的话（而不是 panic）。
    #[test]
    fn non_object_payload_is_reported_in_chinese() {
        let error = CHECK.validate(&json!("oops")).expect_err("字符串不是对象");
        assert!(error.contains("JSON 对象") && error.contains("字符串"), "{error}");
        let error = CHECK.validate(&Value::Null).expect_err("null 不是对象");
        assert!(error.contains("null"), "{error}");
    }
}
