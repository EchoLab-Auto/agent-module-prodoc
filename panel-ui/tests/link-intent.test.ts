//! 聊天链接的解析与意图传递。
//!
//! ## 为什么这组测试必须存在
//!
//! 解析规则在两个地方各写了一遍：
//!
//! - **生成方**：`agent-module-prodoc` 的 `links.rs`（工具用它拼 href，并保证
//!   "以 `.md` 结尾"从而被渲染器拦截）；
//! - **消费方**：本模块的 `link-intent.ts`（面板解析出根与相对路径）。
//!
//! 两处漂移的症状是**链接生成了、点进来定位不到**——没有报错、没有日志，只是
//! 跳到文档视图然后停在原地。所以这里用的几张表与 Rust 侧的单测逐条对应
//! （带根 / 不带根 / 一层深的根 / 中文与空格），任一侧改了规则另一侧就会红。

import { beforeEach, describe, expect, it } from 'vitest';
import {
  PREFIX,
  linkIntentRevision,
  parseLink,
  resetLinkIntentForTest,
  setLinkIntent,
  takeLinkIntent,
} from '../link-intent';

/** 按 Rust 侧 `links::build` 的规则拼一条链接（测试里复刻，用来对照）。 */
function build(root: string | null, path: string): string {
  const encode = (text: string) =>
    Array.from(new TextEncoder().encode(text))
      .map((byte) => {
        const char = String.fromCharCode(byte);
        return /[A-Za-z0-9\-_.~]/.test(char)
          ? char
          : `%${byte.toString(16).toUpperCase().padStart(2, '0')}`;
      })
      .join('');
  const encodedPath = path.split('/').map(encode).join('/');
  return root === null ? `${PREFIX}${encodedPath}` : `${PREFIX}${encode(root)}/${encodedPath}`;
}

describe('parseLink：与模块侧生成的链接逐条对齐', () => {
  it('带根的链接能解回根与相对路径', () => {
    const href = build('/root/work/docs', 'guide/a.md');
    expect(parseLink(href)).toEqual({ root: '/root/work/docs', path: 'guide/a.md' });
  });

  it('不带根的链接（手写形式）只给路径', () => {
    const href = build(null, 'guide/a.md');
    expect(parseLink(href)).toEqual({ root: null, path: 'guide/a.md' });
  });

  it('一层深的根也不能退化成"无根"', () => {
    // 判别靠"编码后首段是否为 %2F"，不靠层数——按层数判会在这里错。
    expect(parseLink(build('/d', 'a.md'))).toEqual({ root: '/d', path: 'a.md' });
  });

  it('中文、空格、井号都能原样回来', () => {
    const path = '我的 文档/第#1 章.md';
    expect(parseLink(build('/root/文档群', path))).toEqual({
      root: '/root/文档群',
      path,
    });
  });

  it('首段是中文的无根链接不会崩（曾用 `first[..3]` 切在字符中间）', () => {
    expect(parseLink(`${PREFIX}文档/a.md`)).toEqual({ root: null, path: '文档/a.md' });
  });

  it('尾部多带锚点 / 查询串也照样定位', () => {
    expect(parseLink(`${build('/r', 'a.md')}#section`)).toEqual({ root: '/r', path: 'a.md' });
    expect(parseLink(`${build('/r', 'a.md')}?x=1`)).toEqual({ root: '/r', path: 'a.md' });
  });
});

describe('parseLink：不是本模块的链接一律不认领', () => {
  it('外链 / 标题锚点 / 相对文档链接都不是', () => {
    for (const href of ['https://example.com', '#some-heading', './docs/a.md', '/abs/a.md']) {
      expect(parseLink(href), href).toBeNull();
    }
  });

  it('空与前缀残缺都不是', () => {
    expect(parseLink('')).toBeNull();
    expect(parseLink(PREFIX)).toBeNull();
    // 只有根、没有文档：定位不到任何框。
    expect(parseLink(`${PREFIX}%2Froot`)).toBeNull();
  });
});

describe('意图：取一次即清', () => {
  beforeEach(() => resetLinkIntentForTest());

  it('取走之后就没有了（刷新不会莫名跳回上次那篇）', () => {
    setLinkIntent({ root: '/r', path: 'a.md' });
    expect(takeLinkIntent()).toEqual({ root: '/r', path: 'a.md' });
    expect(takeLinkIntent()).toBeNull();
  });

  it('版本号每次递增（已停在文档视图时靠它醒来）', () => {
    const before = linkIntentRevision.value;
    setLinkIntent({ root: null, path: 'a.md' });
    expect(linkIntentRevision.value).toBe(before + 1);
    setLinkIntent({ root: null, path: 'b.md' });
    expect(linkIntentRevision.value).toBe(before + 2);
  });
});

describe('按钮外观：样式必须跟着扩展走', () => {
  // 这条守的是"样式别在构建里丢掉"。`import './link-button.css'` 依赖
  // `vite.config.ts` 的 inlineCss 插件把产物里的 css asset 抽出来内联进
  // `index.js`——插件一坏，样式就静默消失：链接还是能点、只是退回成一条
  // 下划线文字，而命令行里没有任何提示。
  it('源码里 import 了按钮样式（否则构建产物不会有它）', async () => {
    const { readFileSync } = await import('node:fs');
    const src = readFileSync(new URL('../index.ts', import.meta.url), 'utf8');
    expect(src).toContain("import './link-button.css';");
  });

  it('样式里没有间距/尺寸魔法数字（除 §七 豁免的 1px 发丝边框）', async () => {
    const { readFileSync } = await import('node:fs');
    const css = readFileSync(new URL('../link-button.css', import.meta.url), 'utf8');
    // 去掉注释再判（注释里会举例提到 `padding: 2px 12px`）。
    const body = css
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .split('\n')
      .filter((line) => !line.trim().startsWith('*'))
      .join('\n');
    const literal = [...body.matchAll(/(?<![\w.-])(\d+)px/g)]
      .map((m) => m[1])
      // 1px 是发丝级边框，design-philosophy §七 明文豁免。
      .filter((v) => v !== '1');
    expect(
      literal,
      `这些 px 字面量该换成 --nm-spacing-* / --nm-border-radius-* / --nm-font-*：${literal.join(', ')}`,
    ).toEqual([]);
  });

  it('标签里不带 emoji（图标必须来自 ui-frame 注册表）', async () => {
    const { readFileSync } = await import('node:fs');
    const css = readFileSync(new URL('../link-button.css', import.meta.url), 'utf8');
    expect(css).not.toMatch(/content:\s*['"][^'"]*[\u{1F300}-\u{1FAFF}]/u);
  });

  it('样式表的选择器能压过底层链接样式，且只命中本模块的链接', async () => {
    const { readFileSync } = await import('node:fs');
    const css = readFileSync(new URL('../link-button.css', import.meta.url), 'utf8');
    // 双属性选择器：特异性 0,2,1（hover 0,3,1），稳定压过 Markdown 渲染器的
    // `.neumorphism-markdown-content a`（0,1,1 / hover 0,2,1）——单写前缀选择器
    // 是同分，谁赢取决于样式表加载顺序，而扩展的 style 是运行期插的。
    expect(css).toContain("a[href^='#prodoc/'][href$='.md']");
    // 限定在聊天气泡内：文档画布里的正文也用同一个 Markdown 渲染器，而那里
    // 的 prodoc 链接不会走 `linkAction`（点了没反应）。样式化它等于把一个
    // 死控件打扮成可点的样子。
    expect(css).toMatch(/\.msg-item a\[href\^/);
    // hover 必须显式关掉下划线——底层 `a:hover` 会给链接加回来。
    expect(css).toMatch(/:hover\s*\{[^}]*text-decoration:\s*none/);
  });
});
