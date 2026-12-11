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
