//! 流向轴：树往哪边长。
//!
//! 这一条只有**看渲染出的 SVG** 才知道对错：分流轴（`flow`）是内部 computed，
//! 输了也只是连线从头/底出发而不是从右/左边出发——画布照旧能打开。
//!
//! 判据是 `direction` 从哪来：坐标。分层树既可以画在 y 上（自上而下，上游
//! 默认），也可以画在 x 上（自左向右）。这里给两份几何形状完全对称的文档图，
//! 断言连线分别从**底边**和**右边**出发。
//!
//! @vitest-environment happy-dom

import { createApp } from 'vue';
import { afterEach, describe, expect, it } from 'vitest';
import { DocGraphViewer } from '../vendor/prodoc-renderer/index.js';

/** 框尺寸取渲染器缺省值。 */
const W = 220;
const H = 96;

/**
 * 造一棵「根 + 两个子」的树。
 *
 * `axis` 决定这棵树画在哪个轴上：`tb` 把子节点排到下方（层轴 = y），
 * `lr` 排到右方（层轴 = x）。两种情况下层内离散都只有一条（另一轴 0），
 * 所以分流判据必须靠「层内紧、层间松」区分，而不是靠谁跨度大。
 */
function tree(axis: 'tb' | 'lr') {
  const layer = (index: number) => (axis === 'lr' ? index * 300 : index * 168);
  const sibling = (index: number) => (axis === 'lr' ? index * 168 : index * 300);
  const box = (id: string, depth: number, row: number) => {
    const x = axis === 'lr' ? 48 + layer(depth) : 48 + sibling(row);
    const y = axis === 'lr' ? 48 + sibling(row) : 48 + layer(depth);
    return { id, depth, x, y };
  };
  const nodes = [box('root', 0, 0), box('a', 1, 1), box('b', 1, 2), box('c', 1, 3)];
  const files: Record<string, string> = {};
  for (const node of nodes) {
    const links = node.id === 'root' ? '\nlink: [a, b, c]' : '';
    files[`${node.id}.md`] =
      `---\nid: ${node.id}\ntitle: ${node.id}\nx: ${node.x}\ny: ${node.y}${links}\n---\n# ${node.id}\n`;
  }
  return { files, nodes };
}

let mounted: { unmount: () => void } | null = null;

function mountViewer(files: Record<string, string>): HTMLElement {
  const host = document.createElement('div');
  document.body.appendChild(host);
  const app = createApp(DocGraphViewer, { files, saveHandler: () => {}, deleteHandler: () => {} });
  app.mount(host);
  mounted = app;
  return host;
}

afterEach(() => {
  mounted?.unmount();
  mounted = null;
  document.body.innerHTML = '';
});

/** 取某条边的起点（`M x y` 的前两个数）。 */
function startOf(host: HTMLElement, index = 0): { x: number; y: number } {
  const paths = [...host.querySelectorAll('.pd-relation path:not(.pd-relation-hit)')];
  const d = paths[index]?.getAttribute('d') ?? '';
  const [x, y] = d.match(/-?\d+(?:\.\d+)?/g)?.map(Number) ?? [];
  return { x, y };
}

/** 根框：坐标最靠上的那个（两种几何里它的 id 都是 root）。 */
function rootBox(host: HTMLElement): HTMLElement {
  return host.querySelector('.pd-doc-box--d0') as HTMLElement;
}

describe('流向轴 2026-11-flow-axis', () => {
  it('自上而下的图：边从根框的**底边中点**出发', () => {
    const { files } = tree('tb');
    const host = mountViewer(files);
    const root = rootBox(host);
    const start = startOf(host);
    expect(start.x).toBeCloseTo(Number(root.style.left.replace('px', '')) + W / 2, 0);
    expect(start.y).toBeCloseTo(Number(root.style.top.replace('px', '')) + H, 0);
  });

  it('自左向右的图：边从根框的**右边中点**出发', () => {
    const { files } = tree('lr');
    const host = mountViewer(files);
    const root = rootBox(host);
    const start = startOf(host);
    expect(start.x).toBeCloseTo(Number(root.style.left.replace('px', '')) + W, 0);
    expect(start.y).toBeCloseTo(Number(root.style.top.replace('px', '')) + H / 2, 0);
  });

  it('显式 `direction` 覆盖推断：坐标是横的也可以强制按竖的画', () => {
    const { files } = tree('lr');
    const host = document.createElement('div');
    document.body.appendChild(host);
    const app = createApp(DocGraphViewer, {
      files,
      direction: 'tb',
      saveHandler: () => {},
      deleteHandler: () => {},
    });
    app.mount(host);
    mounted = app;
    const start = startOf(host);
    // 竖着画时，根与子水平重叠 → 不该是右边中点（x = root.x + W）
    expect(start.x).not.toBeCloseTo(Number(host.querySelector('.pd-doc-box--d0').style.left.replace('px', '')) + W, 0);
  });
});
