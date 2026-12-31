//! `--mcp` 形态的命令行参数与模块配置加载。
//!
//! ## 为什么配置要在这里再读一遍
//!
//! 宿主形态下 `Config` 由 `mount` 从 `modules.toml` 的 `[module.config]`
//! 反序列化后注入（见 `lib.rs` 的 `module_with_state`）。MCP 形态没有宿主，
//! 但**白名单必须还在**：`prodoc_check` 的 `root` 是任意绝对路径，少了沙箱，
//! 这个 MCP server 就是一个"读任意 `.md`"的接口。
//!
//! 所以这里给两条**显式**通道，都不猜位置：
//!
//! | 参数 | 作用 |
//! |---|---|
//! | `--roots <a,b>` | 直接给白名单（逗号分隔，可重复） |
//! | `--config <path>` | 读一份 TOML：**整个 `modules.toml`**（按模块 id 取 `[module.config]`）或**裸配置表**都认 |
//!
//! 两者都给时 `--roots` 赢：命令行是"这一次"的意图，配置文件是"平时"的。
//!
//! ### 两个都不给呢
//!
//! 用 `Config::default()`——`roots` 为空，而模块对空 `roots` 的语义是**回退
//! `HOME`**（`document/config.md`「发现范围即沙箱」写的就是这一条）。刻意不在
//! 这里另定一套缺省：
//!
//! - 另定一套 = 同一个模块"怎么启动"决定了"能读哪里"。两种形态对同一份配置
//!   给出不同的沙箱，是比"回退 HOME"更难排查的惊喜。
//! - 回退 HOME **不是静默的**：启动日志会把它喊出来，`get_info` 的 description
//!   与 instructions 里也写着生效的根（见 `mcp_server.rs`）。
//!
//! 想收紧就在启动参数里写明 `--roots`；这也是唯一会被写进日志的东西。

use std::path::{Path, PathBuf};

use crate::{Config, MODULE_ID};

/// `--mcp` 形态接受的参数（解析结果）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// 走 MCP server 形态（否则本二进制没有可做的事，见 `main.rs`）。
    pub mcp: bool,
    /// `--config <path>`：模块配置来源。
    pub config: Option<PathBuf>,
    /// `--roots <a,b>`：显式白名单（压过 `--config` 里的 `roots`）。
    pub roots: Vec<String>,
}

/// 用法说明（`--help`、参数写错时打这一份）。
pub const USAGE: &str = "\
用法：
  agent-module-prodoc                      以宿主帧协议启动（modules.toml 的
                                           kind = \"stdio\" 条目就这样拉起它）
  agent-module-prodoc --mcp [--config <path>] [--roots <a,b>]

  --mcp             以 MCP server 形态启动（stdio，换行分隔的 JSON-RPC）。
  --config <path>   模块配置（TOML）：整个 modules.toml（按模块 id 取
                    [module.config]）或裸配置表都认。字段见 document/config.md。
  --roots <a,b>     文档根白名单（逗号分隔，可重复给）。给了就压过 --config 的
                    roots；两个都不给时回退 HOME（与宿主形态的空 roots 同义）。

不给 --mcp 时走宿主帧协议：配置由宿主握手（Hello.config）下发，不需要
--config / --roots。";

/// 解析参数。
///
/// **不认识的参数直接报错**（而不是像参考实现那样忽略）：MCP server 由 MCP
/// 客户端按它的配置文件拉起，命令行里不会有别人塞进来的标志；此时拼错一个
/// `--rotos` 若被静默忽略，结果就是"白名单没生效、回退到 HOME"，而日志里
/// 看不出用户本来想干什么。宁可起不来。
pub fn parse<I>(args: I) -> Result<Options, String>
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mcp" => options.mcp = true,
            "--config" => {
                let raw = value_of(&mut args, "--config")?;
                options.config = Some(PathBuf::from(raw));
            }
            "--roots" => {
                let raw = value_of(&mut args, "--roots")?;
                for part in raw.split(',') {
                    let part = part.trim();
                    if !part.is_empty() {
                        options.roots.push(part.to_string());
                    }
                }
            }
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => {
                return Err(format!(
                    "不认识的参数：{other}\n\n{USAGE}"
                ))
            }
        }
    }
    Ok(options)
}

/// 取一个开关后面的值（缺了或空串都算写错）。
fn value_of<I>(args: &mut I, flag: &str) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    match args.next() {
        Some(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(format!("{flag} 后面要给一个值\n\n{USAGE}")),
    }
}

/// 解析出 MCP 形态要用的模块配置。
///
/// 失败一律是"起不来"：配置读不懂还硬起，表现是"工具在、但每次调用都说根不在
/// 白名单里"，比一个明确的启动失败难查得多。
pub fn load_config(options: &Options) -> Result<Config, String> {
    let mut config = match &options.config {
        Some(path) => read_config_file(path)?,
        None => Config::default(),
    };
    if !options.roots.is_empty() {
        // 显式白名单**当场验一遍**：`allowed_roots` 会丢掉不存在的目录，
        // 若用户给的几个根全不存在，白名单就退化成空 → 回退 HOME。那正好是
        // "我要收紧"变成"开到最大"，静默发生、事后无从发现。宁可起不来。
        for root in &options.roots {
            let path = Path::new(root);
            let resolved = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            if !resolved.is_dir() {
                return Err(format!(
                    "--roots 里的 {} 不存在或不是目录：{}（白名单只收目录的绝对路径）",
                    root,
                    resolved.display()
                ));
            }
        }
        config.roots = options.roots.clone();
    } else {
        // 配置文件里的根沿用宿主的宽松语义（不挡启动），但要**说出来**：
        // 不存在的根会被沙箱丢掉，全丢光就回退 HOME。
        for root in &config.roots {
            let path = Path::new(root);
            let resolved = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            if !resolved.is_dir() {
                tracing::warn!(
                    root = %resolved.display(),
                    "配置里的文档根不存在或不是目录：它不会生效；若全部无效，白名单回退 HOME"
                );
            }
        }
    }
    // 白名单里的相对路径按**启动时的 CWD** 定死：MCP 客户端的工作目录不可控，
    // 留一个相对路径进 `Config` 会让"允许哪些目录"取决于之后谁 chdir。
    config.roots = config
        .roots
        .iter()
        .map(|root| absolutize(root))
        .collect();
    Ok(config)
}

fn absolutize(root: &str) -> String {
    match std::path::absolute(Path::new(root)) {
        Ok(path) => path.to_string_lossy().into_owned(),
        // 取不到绝对形式就原样留着：`check_allowed` 还会 canonicalize 一次，
        // 真的不可用会在那里报"路径不可访问"，不需要在这里编一个路径。
        Err(_) => root.to_string(),
    }
}

/// 读配置文件：整个 `modules.toml` 或裸配置表。
pub fn read_config_file(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("读不了配置文件 {}：{error}", path.display()))?;
    let document: toml::Value = toml::from_str(&text)
        .map_err(|error| format!("配置文件 {} 不是合法 TOML：{error}", path.display()))?;
    let section = config_section(&document, path)?;
    // 转换成 JSON 再反序列化：`Config` 的 `deny_unknown_fields` 只有一份实现，
    // 不为 TOML 另写一套（两套校验器迟早各说各话）。
    let json = serde_json::to_value(&section)
        .map_err(|error| format!("配置文件 {} 的配置段无法转换：{error}", path.display()))?;
    serde_json::from_value(json).map_err(|error| {
        format!(
            "配置文件 {} 的配置不合法：{error}\n\
             （字段名写错会报错、不静默忽略；字段清单见 document/config.md）",
            path.display()
        )
    })
}

/// 从一份 TOML 文档里取出"本模块的配置表"。
///
/// 认三种形状：
///
/// ```toml
/// # 1) 整个 modules.toml（[[module]] 数组里按 id 找）
/// [[module]]
/// id = "echo-agent.prodoc"
/// [module.config]
/// roots = ["/srv/docs"]
///
/// # 2) 单独一段 [module.config]
/// [module.config]
/// roots = ["/srv/docs"]
///
/// # 3) 裸配置表
/// roots = ["/srv/docs"]
/// ```
fn config_section(document: &toml::Value, path: &Path) -> Result<toml::Value, String> {
    let Some(module) = document.get("module") else {
        return Ok(document.clone());
    };
    let entry = match module {
        toml::Value::Array(items) => items
            .iter()
            .find(|item| item.get("id").and_then(toml::Value::as_str) == Some(MODULE_ID)),
        toml::Value::Table(_) => Some(module),
        _ => None,
    };
    let Some(entry) = entry else {
        let ids: Vec<String> = match module {
            toml::Value::Array(items) => items
                .iter()
                .filter_map(|item| item.get("id").and_then(toml::Value::as_str))
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        };
        return Err(format!(
            "配置文件 {} 里没有 id = \"{MODULE_ID}\" 的 [[module]] 条目（有的 id：{}）",
            path.display(),
            match ids.is_empty() {
                true => "（没有可用的 id）".to_string(),
                false => ids.join("、"),
            }
        ));
    };
    Ok(entry
        .get("config")
        .cloned()
        // 有这条 [[module]] 但没写 [module.config] = 全缺省，不是错误。
        .unwrap_or_else(|| toml::Value::Table(Default::default())))
}

/// 生效沙箱的一句话自述（启动日志与 `get_info` 共用）。
pub fn describe_roots(roots: &[PathBuf]) -> String {
    if roots.is_empty() {
        return "无——HOME 不可用，任何 root 都会被拒".to_string();
    }
    roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("、")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| item.to_string()).collect()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "echo-prodoc-cli-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    /// ①`--mcp` 参数解析：不给就是宿主形态（`mcp = false`）。
    #[test]
    fn parses_the_mcp_flag_and_its_options() {
        let parsed = parse(args(&["--mcp"])).expect("解析");
        assert!(parsed.mcp);
        assert_eq!(parsed.config, None);
        assert!(parsed.roots.is_empty());

        assert!(!parse(args(&[])).expect("解析").mcp, "缺省不是 MCP 形态");

        let parsed = parse(args(&["--mcp", "--config", "/tmp/modules.toml"])).expect("解析");
        assert_eq!(parsed.config, Some(PathBuf::from("/tmp/modules.toml")));

        // 逗号分隔 + 重复给：两种写法都收，空段丢掉。
        let parsed = parse(args(&[
            "--mcp",
            "--roots",
            "/a,/b,",
            "--roots",
            " /c ",
        ]))
        .expect("解析");
        assert_eq!(parsed.roots, vec!["/a", "/b", "/c"]);
    }

    /// 参数写错必须**起不来**：拼错的 `--roots` 被忽略 = 白名单静默回退 HOME。
    #[test]
    fn unknown_or_incomplete_flags_are_rejected() {
        let error = parse(args(&["--mcp", "--rotos", "/a"])).expect_err("未知参数");
        assert!(error.contains("--rotos"), "{error}");
        assert!(error.contains("用法"), "{error}");

        for flag in ["--config", "--roots"] {
            let error = parse(args(&["--mcp", flag])).expect_err("缺值");
            assert!(error.contains(flag), "{error}");
        }
        assert!(parse(args(&["--help"])).is_err(), "帮助走同一条出口");
    }

    /// ④缺省 roots：不给 `--roots` / `--config` 时是空表，语义是"回退 HOME"
    /// （与宿主形态的空 roots 同一条规则，不另定一套）。
    #[test]
    fn default_roots_are_empty_and_mean_home() {
        let options = parse(args(&["--mcp"])).expect("解析");
        let config = load_config(&options).expect("加载");
        assert!(config.roots.is_empty(), "缺省不写死任何根");
        assert_eq!(
            config.require_marker,
            Config::default().require_marker,
            "缺省的其余字段与 Config::default() 一致"
        );

        // 空 roots 的生效沙箱就是 HOME（HOME 可用时）——这正是 `check_allowed`
        // 的语义，测试把"没有惊喜"钉在这里。
        let effective = crate::commands::effective_roots(&config);
        match std::env::var_os("HOME").map(PathBuf::from) {
            Some(home) if home.is_dir() => {
                assert_eq!(effective, vec![home], "空 roots 应当回退 HOME");
            }
            _ => assert!(effective.is_empty(), "HOME 不可用时没有任何允许根"),
        }
    }

    /// `--roots` 压过配置文件；相对路径按启动时的 CWD 定死。
    #[test]
    fn roots_flag_overrides_the_config_file() {
        let dir = temp_dir("override");
        let path = dir.join("modules.toml");
        std::fs::write(
            &path,
            "[[module]]\nid = \"echo-agent.prodoc\"\n[module.config]\nroots = [\"/from/config\"]\n",
        )
        .expect("write");
        let docs = dir.join("docs");
        std::fs::create_dir_all(&docs).expect("mkdir");
        let options = parse(args(&[
            "--mcp",
            "--config",
            &path.to_string_lossy(),
            "--roots",
            &docs.to_string_lossy(),
        ]))
        .expect("解析");
        let config = load_config(&options).expect("加载");
        assert_eq!(config.roots.len(), 1);
        assert_eq!(config.roots[0], docs.to_string_lossy(), "--roots 压过配置文件");
        assert!(Path::new(&config.roots[0]).is_absolute(), "根要留成绝对路径");

        // 显式给了不存在的根 = 起不来（否则白名单会静默退化成 HOME）。
        let options = parse(args(&["--mcp", "--roots", "/definitely/not/here"])).expect("解析");
        let error = load_config(&options).expect_err("不存在的根应当报错");
        assert!(error.contains("--roots"), "{error}");
        assert!(error.contains("/definitely/not/here"), "{error}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `--config` 认三种形状：整个 modules.toml / 单独 [module.config] / 裸配置表。
    #[test]
    fn config_file_accepts_modules_toml_and_bare_tables() {
        let dir = temp_dir("config");
        let cases = [
            (
                "modules.toml",
                "[[module]]\nid = \"echo-agent.checklist\"\n[module.config]\ndata_dir = \"/tmp\"\n\n\
                 [[module]]\nid = \"echo-agent.prodoc\"\n[module.config]\nroots = [\"/a\"]\nmax_files = 7\n",
            ),
            (
                "section.toml",
                "[module.config]\nroots = [\"/a\"]\nmax_files = 7\n",
            ),
            ("bare.toml", "roots = [\"/a\"]\nmax_files = 7\n"),
        ];
        for (name, body) in cases {
            let path = dir.join(name);
            std::fs::write(&path, body).expect("write");
            let config = read_config_file(&path).expect(name);
            assert_eq!(config.roots, vec!["/a"], "{name}");
            assert_eq!(config.max_files, 7, "{name}");
            assert!(config.require_marker, "其余字段走缺省：{name}");
        }

        // 字段名写错要报错而不是静默忽略（`deny_unknown_fields` 只有一份实现）。
        let path = dir.join("typo.toml");
        std::fs::write(&path, "roots = [\"/a\"]\nmax_file = 1\n").expect("write");
        let error = read_config_file(&path).expect_err("拼错的字段名应当报错");
        assert!(error.contains("max_file"), "{error}");

        // 整份 modules.toml 里没有本模块的条目 → 明确说缺哪一条，而不是把
        // 整份文件当配置表去校验（那样报的是"unknown field module"）。
        let path = dir.join("other.toml");
        std::fs::write(
            &path,
            "[[module]]\nid = \"echo-agent.checklist\"\n[module.config]\ndata_dir = \"/tmp\"\n",
        )
        .expect("write");
        let error = read_config_file(&path).expect_err("缺条目");
        assert!(error.contains(MODULE_ID), "{error}");
        assert!(error.contains("echo-agent.checklist"), "{error}");

        // 不合法的 TOML：报错带路径。
        let path = dir.join("broken.toml");
        std::fs::write(&path, "roots = [\"/a\"\n").expect("write");
        let error = read_config_file(&path).expect_err("坏 TOML");
        assert!(error.contains("broken.toml"), "{error}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
