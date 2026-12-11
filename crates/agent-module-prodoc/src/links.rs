//! 会话里的「文档图定位链接」——拼装、解析、以及给 `ProDocDocs` 用的文档清单。
//!
//! ## 它解决什么
//!
//! agent 在回复里写一个链接，用户点一下，面板切到「文档」视图、打开对应文档群、
//! 在画布上把这篇文档的框居中。链接由本模块**生成并校验**，而不是让模型自己拼
//! 一个大概对的路径——拼错的表现是"点了跳到一个不存在的节点"，而且没有任何
//! 报错痕迹。
//!
//! ## 为什么是 `#prodoc/...` 这种形状
//!
//! 三个约束叠出来的形状，每一条都不是随便定的：
//!
//! 1. **必须能过 DOMPurify**（消息正文是 `marked` 输出再净化的产物）。渲染器
//!    只拦截三类 href：以 `/` 开头、以 `.` 开头、或以 `.md` 结尾。而 DOMPurify
//!    的默认 URI 白名单会**整条删掉**自定义协议（`prodoc://…` 的 href 直接消失，
//!    元素还在、点了没反应），只放行 `http(s)` / `mailto` / 相对路径 / `#` 锚点。
//!    于是"能被拦截"与"能过净化"的交集只剩一种：**以 `#` 开头、以 `.md` 结尾**。
//! 2. **不能被浏览器当成锚点处理**。`#prodoc/...` 匹配不到任何 `id`，浏览器
//!    不会滚动；而渲染器会先 `preventDefault` 再 emit，地址栏也不动。
//! 3. **根路径要能带过去**。用户可能停在另一个文档群上，链接得说明"是哪个根"。
//!
//! ## 根的判别：编码后的第一个字符就是信号
//!
//! 带根的链接把绝对路径整段 `percent-encode`，于是它**必然以 `%2F` 开头**（绝对
//! 路径以 `/` 开始）。不带根的写法（手写链接的便利形式）以普通字符开头。判别不
//! 靠"有几段"——那要看路径层数，而层数没有上界：
//!
//! ```text
//! #prodoc/%2Froot%2Fwork%2Fdocs/index.md   → 根 = /root/work/docs，文档 docs/index.md（相对根是 index.md）
//! #prodoc/index.md                          → 根 = 当前打开的根，文档 index.md
//! ```

use std::collections::BTreeMap;

use crate::check::{parse_frame, Param};

/// 链接的固定前缀（解析与拼装共用这一个常量）。
pub const PREFIX: &str = "#prodoc/";

/// 一个已解析的定位目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 文档根（绝对路径）。`None` = 用面板当前打开的根。
    pub root: Option<String>,
    /// 相对路径（`/` 分隔，已解码）。
    pub path: String,
}

/// 单段 percent-encode（`encodeURIComponent` 的子集：只保留 URL 非保留字符）。
///
/// **保留 `.` 是硬要求**：渲染器靠 `href.endsWith(".md")` 决定拦不拦，把点编码
/// 成 `%2E` 会让整条链接变成普通链接——点了什么都不发生，而且看不出为什么。
fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 单段 percent-decode（全解，包括 `/`）。
///
/// 与 [`crate::check::normalize_doc_ref`] 的解码不同：那里刻意保留保留字符的
/// 编码，因为它在解析作者手写的 `link`（要防 `%2F` 被当成路径分隔符）；这里解
/// 的是我们自己编的整段根路径，`%2F` **本就该**还原成 `/`。
fn decode_segment(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &text[index + 1..index + 3];
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 相对路径按段编码后拼回（`docs/我的 文档.md` → `docs/%E6%88%91...%20...`）。
fn encode_path(path: &str) -> String {
    path.split('/')
        .map(encode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// 按 `/` 拆段、逐段解码后再拼回（分隔符本身不解码）。
fn decode_segments(text: &str) -> String {
    text.split('/')
        .map(decode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// 拼一个链接（不含标签文字）。
///
/// `root` 给 `Some` 时把根编进链接（工具生成的链接都带根：用户可能停在另一个
/// 文档群上，带根才不会"打开了却找不到这篇"）。
pub fn build(root: Option<&str>, path: &str) -> String {
    let path = normalize_path(path);
    match root {
        Some(root) => format!("{PREFIX}{}/{}", encode_segment(root.trim()), encode_path(&path)),
        None => format!("{PREFIX}{}", encode_path(&path)),
    }
}

/// 归一化相对路径：反斜杠转斜杠、去掉开头的 `./` 与 `/`、折叠空段。
///
/// 只做"同一篇文档的不同写法"归一，不处理 `..`——越出文档根在沙箱层就该被拒，
/// 在这里悄悄折叠掉反而掩盖了越权。
pub fn normalize_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// 解析一条 href；不是定位链接时给 `None`（调用方据此放行默认行为）。
pub fn parse(href: &str) -> Option<Target> {
    let rest = href.trim().strip_prefix(PREFIX)?;
    // 允许尾巴上带别的东西（模型偶尔会自己加 `#` 或标题锚点）：只取到第一个
    // `#` / `?` 之前的部分，剩下的本来也不影响定位。
    //
    // 注意 `%23` 是编码后的 `#`（文件名里真有个井号），与截断用的裸 `#` 不同，
    // 按字符切不会误伤它。
    let rest = rest.split(['#', '?']).next().unwrap_or("");
    if rest.is_empty() {
        return None;
    }
    let mut segments = rest.split('/');
    let first = segments.next().unwrap_or("");
    // 判别带根的写法：编码后的绝对路径必以 `%2F` 开头（见模块文档）。
    //
    // 按**字节**比而不是 `first[..3]`：首段可能是多字节文本（`#prodoc/文档/a.md`），
    // 按字符下标切会落在字符中间直接 panic。
    let head = first.as_bytes();
    let has_root = head.len() >= 3
        && head[0] == b'%'
        && head[1] == b'2'
        && head[2].eq_ignore_ascii_case(&b'F');
    if !has_root {
        let path = normalize_path(&decode_segments(rest));
        return if path.is_empty() {
            None
        } else {
            Some(Target { root: None, path })
        };
    }
    let root = decode_segment(first);
    let path = normalize_path(&decode_segments(&segments.collect::<Vec<_>>().join("/")));
    if path.is_empty() {
        return None;
    }
    Some(Target {
        root: Some(root),
        path,
    })
}

/// 转义链接文字里会破坏 Markdown 结构的字符（`]` 与换行）。
fn escape_label(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace(['\n', '\r'], " ")
}

/// 拼一条完整的 Markdown 链接（工具回执里就是它，模型原样贴进回复）。
pub fn markdown_link(root: &str, path: &str, label: &str) -> String {
    format!("[{}]({})", escape_label(label), build(Some(root), path))
}

/// 一篇文档在清单里的一行。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DocEntry {
    /// 相对路径（`/` 分隔）。
    pub path: String,
    /// 显示标题：参数区 `title` → 首个 `#` 标题 → 文件名。
    pub title: String,
    /// 参数区 `id`（画布上的节点标识；手写 link 引用的是它）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl DocEntry {
    /// 这条文档的完整链接（工具回执 / 清单里直接给，模型不必自己拼）。
    ///
    /// 标签就是**纯标题**，不带任何 emoji / 符号。按钮外观由面板侧的样式给
    /// （`panel-ui/link-button.css`）——图标属于"控件视觉"，必须来自 ui-frame
    /// 注册表，而 Markdown 渲染出来的裸 HTML 里插不进组件。与其塞一个 emoji
    /// 顶替（那是图标规范明令禁止的），不如让文字自己说话。
    pub fn link(&self, root: &str) -> String {
        markdown_link(root, &self.path, &self.title)
    }
}

/// 从一篇文档的正文里取标题。
pub fn doc_title(path: &str, content: &str) -> String {
    let frame = parse_frame(content);
    if let Some(Param::Str(title)) = frame.params.get("title") {
        let title = title.trim();
        if !title.is_empty() {
            return title.to_string();
        }
    }
    for line in frame.body.lines() {
        let line = line.trim();
        if let Some(text) = line.strip_prefix("# ") {
            let text = text.trim();
            if !text.is_empty() {
                return text.trim_end_matches('#').trim().to_string();
            }
        }
    }
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md")
        .to_string()
}

/// 从正文里取参数区 `id`（只认字符串形式）。
pub fn doc_id(content: &str) -> Option<String> {
    match parse_frame(content).params.get("id") {
        Some(Param::Str(id)) if !id.trim().is_empty() => Some(id.trim().to_string()),
        _ => None,
    }
}

/// 把整份快照整理成文档清单，按路径排序。
///
/// `query` 非空时按"路径或标题包含它"过滤（大小写不敏感）——文档群几十篇时，
/// 模型问一句"哪篇讲模块宿主"比逐篇读路径省得多。
pub fn list(files: &BTreeMap<String, String>, query: Option<&str>) -> Vec<DocEntry> {
    let needle = query
        .map(|text| text.trim().to_lowercase())
        .filter(|text| !text.is_empty());
    let mut out: Vec<DocEntry> = files
        .iter()
        .map(|(path, content)| DocEntry {
            path: path.clone(),
            title: doc_title(path, content),
            id: doc_id(content),
        })
        .filter(|entry| match &needle {
            None => true,
            Some(needle) => {
                entry.path.to_lowercase().contains(needle)
                    || entry.title.to_lowercase().contains(needle)
            }
        })
        .collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(path, content)| (path.to_string(), content.to_string()))
            .collect()
    }

    /// 拼出来的链接必须**以 `.md` 结尾**——渲染器靠它决定拦不拦。
    #[test]
    fn built_link_ends_with_md_and_passes_sanitizer() {
        let href = build(Some("/root/work/docs"), "guide/a.md");
        assert!(href.starts_with(PREFIX), "{href}");
        assert!(href.ends_with(".md"), "必须以 .md 结尾，否则渲染器不拦截：{href}");
        // `#` 开头是 DOMPurify 唯一放行的"非 http"写法。
        assert!(href.starts_with('#'), "{href}");
        assert!(!href.contains(' '), "空格必须编码：{href}");
    }

    /// 根的判别只看"编码后是不是以 %2F 开头"，与路径层数无关。
    #[test]
    fn parse_roundtrips_root_and_relative_form() {
        let with_root = build(Some("/root/work/docs"), "guide/a.md");
        let parsed = parse(&with_root).expect("带根链接可解析");
        assert_eq!(parsed.root.as_deref(), Some("/root/work/docs"));
        assert_eq!(parsed.path, "guide/a.md");

        let without_root = build(None, "guide/a.md");
        let parsed = parse(&without_root).expect("无根链接可解析");
        assert_eq!(parsed.root, None);
        assert_eq!(parsed.path, "guide/a.md");
    }

    /// 一层深的带根链接也不能退化成"无根"——这条是旧判别法的坑。
    #[test]
    fn shallow_root_still_carries_root() {
        let href = build(Some("/d"), "a.md");
        let parsed = parse(&href).expect("可解析");
        assert_eq!(parsed.root.as_deref(), Some("/d"));
        assert_eq!(parsed.path, "a.md");
    }

    /// 中文 / 空格 / `#` 混在路径里也要能原样回来。
    #[test]
    fn encode_handles_cjk_space_and_hash() {
        let path = "我的 文档/第#1 章.md";
        let href = build(Some("/root/文档群"), path);
        assert!(href.ends_with(".md"), "{href}");
        let parsed = parse(&href).expect("可解析");
        assert_eq!(parsed.root.as_deref(), Some("/root/文档群"));
        assert_eq!(parsed.path, path);
    }

    /// 不是定位链接的一律返回 `None`（面板据此放行默认点击行为）。
    #[test]
    fn rejects_foreign_links() {
        assert!(parse("https://example.com").is_none());
        assert!(parse("#some-heading").is_none());
        assert!(parse("#prodoc/").is_none());
        assert!(parse("./docs/a.md").is_none());
        assert!(parse("#prodoc/%2Froot").is_none(), "只有根没有文档");
    }

    /// 模型偶尔会在尾部多带一个锚点：不该因此定位失败。
    #[test]
    fn tolerates_trailing_anchor() {
        let href = format!("{}#section", build(Some("/root/docs"), "a.md"));
        let parsed = parse(&href).expect("可解析");
        assert_eq!(parsed.path, "a.md");
    }

    /// 标题优先级：参数区 `title` → 首个 `#` → 文件名。
    #[test]
    fn title_prefers_frame_then_heading_then_filename() {
        assert_eq!(
            doc_title("a.md", "---\ntitle: \"帧标题\"\n---\n# 正文标题\n"),
            "帧标题"
        );
        assert_eq!(doc_title("a.md", "# 正文标题\n正文"), "正文标题");
        // 回退是文件名去掉 `.md`（标题用于显示，扩展名没有信息量）。
        assert_eq!(doc_title("a.md", "没有标题的正文"), "a");
        assert_eq!(doc_title("guide/b.md", "x"), "b");
    }

    /// 清单：按路径排序、可按关键词过滤，且每条都带可用的链接。
    #[test]
    fn list_sorts_and_filters() {
        let snapshot = files(&[
            ("b.md", "---\ntitle: \"乙\"\n---\n"),
            ("a.md", "---\ntitle: \"甲\"\nid: alpha\n---\n"),
        ]);
        let all = list(&snapshot, None);
        assert_eq!(
            all.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            vec!["a.md", "b.md"]
        );
        assert_eq!(all[0].id.as_deref(), Some("alpha"));
        assert_eq!(all[0].link("/root/docs"), "[甲](#prodoc/%2Froot%2Fdocs/a.md)");

        let hit = list(&snapshot, Some("乙"));
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].path, "b.md");
        assert!(list(&snapshot, Some("不存在的词")).is_empty());
    }

    /// 标签里的 `]` 与换行必须转义，否则模型贴进回复会破坏链接结构。
    #[test]
    fn markdown_link_escapes_label() {
        let link = markdown_link("/r", "a.md", "标题]带括号\n换行");
        assert_eq!(link, "[标题\\]带括号 换行](#prodoc/%2Fr/a.md)");
    }
}
