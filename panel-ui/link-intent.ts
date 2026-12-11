//! 从聊天里的一条链接跳到「文档」视图的某个节点。
//!
//! ## 一次跳转要带两样东西
//!
//! 1. **打开哪个文档群**（根）。链接可以带根，也可以省略（= 用当前打开的根）。
//! 2. **定位到哪一篇**（相对路径）。
//!
//! ## 为什么用模块内的单槽意图，而不是 URL/store
//!
//! 一次跳转的意图只活几毫秒（点链接 → 壳切视图 → 视图组件 setup 或 watcher
//! 醒来）。它不属于任何一方的持久状态：
//!
//! - **不进 URL**：面板没有 router（视图偏好存在 per-tab storage），塞一个
//!   hash 会和渲染器自己的 `#<docPath>` 深链打架；
//! - **不进壳的 store**：那等于让壳持有模块的业务状态（`ui-extensions` 的
//!   边界原则）。
//!
//! 单槽变量 + 版本号是最小的表达：取一次即清（`take`），所以刷新页面后不会
//! 因为"上次的意图还在"而莫名跳到某篇文档。
//!
//! `revision` 是给"已经停在文档视图、又点了另一条链接"这条路径用的——
//! `setMainView` 切到同一个视图 id **不会**重建组件，只有版本号变化才能让
//! `ProDocPanel` 的 watcher 醒来。代价是多一个全局 ref，但它只增不减、
//! 不持有任何文档内容。
//!
//! ## 与模块侧的契约
//!
//! 解析规则必须与 `agent-module-prodoc` 的 `links.rs` **逐条一致**（那是链接
//! 的生成方）。两处漂移的症状是"链接生成了，点进来定位不到"——所以这里的
//! 解析有独立测试，用的是 Rust 侧同样那几张表（带根 / 不带根 / 浅根 / 中文空格）。

import { ref } from 'vue';

/** 链接前缀（与 Rust 侧 `links::PREFIX` 同一个字符串）。 */
export const PREFIX = '#prodoc/';

/** 一次跳转要看的文档。 */
export interface ProDocLinkTarget {
  /** 文档根；`null` = 用当前打开的那个。 */
  root: string | null;
  /** 相对路径（已解码，`/` 分隔）。 */
  path: string;
}

/**
 * 单段 percent-decode（全解，包括 `/`）。
 *
 * 与 Rust 侧 `decode_segment` 同义：解的是我们自己编码的整段根路径，`%2F`
 * 本就该还原成 `/`。解码失败（孤立的 `%`）按原样保留——宁可定位不到，
 * 也不要把链接变成抛异常的源头。
 */
function decodeSegment(text: string): string {
  const bytes: number[] = [];
  for (let index = 0; index < text.length; index += 1) {
    if (text[index] === '%' && index + 2 < text.length) {
      const hex = text.slice(index + 1, index + 3);
      if (/^[0-9a-f]{2}$/i.test(hex)) {
        bytes.push(Number.parseInt(hex, 16));
        index += 2;
        continue;
      }
    }
    const code = text.codePointAt(index) ?? 0;
    for (const byte of new TextEncoder().encode(String.fromCodePoint(code))) bytes.push(byte);
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}

/** 归一化相对路径：反斜杠转斜杠、去空段与 `./`。 */
function normalizePath(raw: string): string {
  return raw
    .trim()
    .replace(/\\/g, '/')
    .split('/')
    .filter((segment) => segment.length > 0 && segment !== '.')
    .join('/');
}

/** 按 `/` 拆段、逐段解码后拼回。 */
function decodeSegments(text: string): string {
  return text
    .split('/')
    .map(decodeSegment)
    .join('/');
}

/**
 * 解析一条链接；不是本模块的定位链接时给 `null`。
 *
 * 判别"带不带根"只看**编码后的首段是否以 `%2F` 开头**：绝对路径必以 `/`
 * 起始，编码后就是 `%2F`；而相对路径的首段不会是它。不看"有几段"——层数
 * 没有上界。
 */
export function parseLink(href: string): ProDocLinkTarget | null {
  if (!href) return null;
  const trimmed = href.trim();
  if (!trimmed.startsWith(PREFIX)) return null;
  // 尾巴上可能带 `#` 锚点或 `?`（模型偶尔会加）：只取前面那段。
  // `%23` 是编码后的 `#`（文件名里真有个井号），与裸 `#` 不同，按字符切不会误伤。
  const rest = trimmed.slice(PREFIX.length).split(/[#?]/)[0] ?? '';
  if (!rest) return null;

  const segments = rest.split('/');
  const first = segments[0] ?? '';
  const hasRoot = /^%2f/i.test(first);
  if (!hasRoot) {
    const path = normalizePath(decodeSegments(rest));
    return path ? { root: null, path } : null;
  }
  const root = decodeSegment(first);
  const path = normalizePath(decodeSegments(segments.slice(1).join('/')));
  return path ? { root, path } : null;
}

/** 待消费的意图（`take` 取一次即清）。 */
let intent: ProDocLinkTarget | null = null;

/**
 * 意图版本号（每次 `setLinkIntent` 递增；视图据此重新取）。
 *
 * "已经停在文档视图、又点了另一条链接"这条路径要靠它：`setMainView` 切到
 * 同一个 id 不重建组件，只有版本号变化才会让 watcher 醒来。
 */
export const linkIntentRevision = ref(0);

/** 记下"点进来时想看的那篇"。 */
export function setLinkIntent(target: ProDocLinkTarget): void {
  intent = target;
  linkIntentRevision.value += 1;
}

/** 取走意图（取一次即清空：避免下一次从顶栏切进来还跳到旧文档）。 */
export function takeLinkIntent(): ProDocLinkTarget | null {
  const value = intent;
  intent = null;
  return value;
}

/** 测试隔离：清空未消费的意图与版本号。 */
export function resetLinkIntentForTest(): void {
  intent = null;
  linkIntentRevision.value = 0;
}
