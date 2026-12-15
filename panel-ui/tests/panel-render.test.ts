// @vitest-environment happy-dom
//! 面板组件的**渲染与交互断言**。
//!
//! ## 为什么需要这一层
//!
//! 纯函数测试证明不了「控件真的在 DOM 里、点得开」。本文件就是为一次真实报障
//! 建的：「有一个下拉菜单没有渲染」。当时的实现是原生 `<select>`：
//!
//! - `appearance: none` 去掉了箭头，在等距扁平的面板里看起来像一行纯文字；
//! - 弹出层由浏览器原生绘制，**颜色跟随系统而不受组件控制**——深色主题下选项
//!   与背景同色，列表看起来是空的；
//! - 选项文字无法带计数/说明。
//!
//! 现在换成自己画的按钮 + `role="listbox"` 列表，样式与行为都在组件里。这个
//! 测试断言的就是"用户能不能看到并点开它"。
//!
//! 用 happy-dom + `@vue/test-utils`（而不是 SSR）是因为要**点**：SSR 只能证明
//! 首次渲染的字符串里有这个元素，证明不了展开后的列表。

import { mount, type VueWrapper } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// 面板运行时提供的两个依赖由 `vitest.config.ts` 的 alias 换成 `tests/stubs/`
// 里的替身（`vi.mock` 只替换求值，不解决模块解析）。
//
// 渲染器必须替换掉：它 240 KB、内部还有一份布局与编辑状态，这里要验的只是
// 「面板有没有把 maxDepth 传下去」。
vi.mock('../vendor/prodoc-renderer/index.js', () => ({
  DocGraphViewer: {
    name: 'DocGraphViewer',
    props: ['files', 'saveHandler', 'deleteHandler', 'maxDepth'],
    template: '<div class="fake-viewer" />',
  },
}));

import ProDocPanel from '../components/ProDocPanel.vue';
import { prodoc } from '../index';
import { bundleKeyOf, depthChoices, depthLabel } from '../prodoc';

/** 摆好一个「已打开」的文档根（顶栏与画布才会渲染）。 */
function openDocument(): void {
  prodoc.root = '/docs';
  prodoc.entries[bundleKeyOf({ team_id: null, core: null, root: '/docs' })] = {
    files: {
      'a.md': '---\nid: a\n---\n# A\n',
      'b.md': '---\nid: b\nlink: [a]\n---\n# B\n',
    },
    skipped: [],
    error: null,
    docs: 2,
    bytes: 64,
    truncated: false,
    loading: false,
    core: '',
  };
}

function mountPanel(): VueWrapper {
  return mount(ProDocPanel, { props: { teamId: null, core: null } });
}

beforeEach(() => {
  openDocument();
});

describe('扫描提示', () => {
  it('扫描完整时不占画布空间', () => {
    const panel = mountPanel();
    expect(panel.find('.prodoc-skipped').exists()).toBe(false);
    panel.unmount();
  });

  it('停止原因优先，分批显示，能搜索未显示的路径与原因', async () => {
    const entry = prodoc.entries[bundleKeyOf({ team_id: null, core: null, root: '/docs' })];
    entry.skipped = Array.from({ length: 60 }, (_, i) => ({ path: `Doc${i}.md`, reason: '读取失败' }));
    entry.skipped.push({ path: 'end.md', reason: '篇数上限' });
    entry.truncated = true;
    const panel = mountPanel();
    const box = panel.get('.prodoc-skipped');
    await box.get('summary').trigger('click');
    expect(box.get('summary').text()).toContain('未载入总数未知');
    expect(box.get('code').text()).toBe('end.md');
    expect(box.findAll('code')).toHaveLength(50);
    await box.get('button').trigger('click');
    expect(box.findAll('code')).toHaveLength(61);
    const input = box.get('input');
    await input.setValue(' DOC59 ');
    expect(box.get('code').text()).toBe('Doc59.md');
    await input.setValue('上限');
    expect(box.findAll('code')).toHaveLength(1);
    await input.setValue('不存在');
    expect(box.text()).toContain('没有匹配记录');
    await input.trigger('keydown', { key: 'Escape' });
    expect(box.findAll('code')).toHaveLength(50);
    expect(entry.skipped[0].path).toBe('Doc0.md');
    panel.unmount();
  });
});
describe('层级下拉（自绘，替代原生 select）', () => {
  it('触发器渲染出「层级」+ 当前档位 + 箭头', () => {
    const wrapper = mountPanel();
    const trigger = wrapper.find('.prodoc-depth-trigger');
    expect(trigger.exists()).toBe(true);
    expect(trigger.text()).toContain('层级');
    expect(trigger.text()).toContain('全部'); // 缺省档位
    // 箭头是图标（原来是字符 ▾）。没有它，触发器看起来就是一段纯文字。
    // 测试里 PanelIcon 是替身（渲染成 `<i class="stub-icon">`），所以判据是
    // "触发器里有一个图标元素"而不是"有个 svg"。
    expect(trigger.find('.stub-icon, svg').exists()).toBe(true);
    wrapper.unmount();
  });

  it('头部结构：标题与摘要同一排，路径单独一行', () => {
    // 摘要挂在两行块的右边会垂直居中，飘在标题与路径之间——看着像没归位。
    const wrapper = mountPanel();
    const line = wrapper.find('.prodoc-root-line');
    expect(line.exists()).toBe(true);
    expect(line.find('.prodoc-root').exists()).toBe(true);
    expect(line.find('.prodoc-summary').exists()).toBe(true);
    // 路径不属于那一排。
    const hint = wrapper.find('.prodoc-root-hint');
    if (hint.exists()) expect(line.find('.prodoc-root-hint').exists()).toBe(false);
    wrapper.unmount();
  });

  it('点一下展开列表，含「全部」与四个固定档位', async () => {
    const wrapper = mountPanel();
    expect(wrapper.find('.prodoc-depth-menu').exists()).toBe(false);

    await wrapper.find('.prodoc-depth-trigger').trigger('click');

    const menu = wrapper.find('.prodoc-depth-menu');
    expect(menu.exists()).toBe(true);
    // 列表项必须**在 DOM 里且带文字**：这正是当初"看起来空了"的那个失败模式。
    const items = menu.findAll('[role="option"]');
    expect(items.map((item) => item.text())).toEqual(['全部', '前 2 层', '前 3 层', '前 4 层', '前 6 层']);
    wrapper.unmount();
  });

  it('选中一档：写入 max-depth、收起列表、更新触发器文案', async () => {
    const wrapper = mountPanel();
    await wrapper.find('.prodoc-depth-trigger').trigger('click');
    const options = wrapper.findAll('[role="option"] button');
    await options[2].trigger('click'); // 「前 3 层」

    expect(wrapper.find('.prodoc-depth-menu').exists()).toBe(false);
    expect(wrapper.find('.prodoc-depth-trigger').text()).toContain('前 3 层');
    // 真的传到画布：否则这个下拉就是空转的 UI。取 **prop** 而不是 attribute
    // ——`maxDepth` 是声明过的 prop，Vue 不会把它落到 DOM 属性上。
    expect(wrapper.findComponent({ name: 'DocGraphViewer' }).props('maxDepth')).toBe(3);

    await wrapper.find('.prodoc-depth-trigger').trigger('click');
    const active = wrapper.findAll('[role="option"]').find((item) => item.classes('is-active'));
    expect(active?.text()).toBe('前 3 层');
    wrapper.unmount();
  });

  it('点别处收起列表', async () => {
    const wrapper = mountPanel();
    await wrapper.find('.prodoc-depth-trigger').trigger('click');
    expect(wrapper.find('.prodoc-depth-menu').exists()).toBe(true);
    document.body.click();
    await wrapper.vm.$nextTick();
    expect(wrapper.find('.prodoc-depth-menu').exists()).toBe(false);
    wrapper.unmount();
  });
});

describe('层级档位的纯逻辑', () => {
  it('固定档位 + 当前值，去重后升序', () => {
    expect(depthChoices(null).map((item) => item.value)).toEqual(['all', '2', '3', '4', '6']);
    // 点层带可以得到不在固定档位里的值：必须被并进来，否则触发器显示空白。
    expect(depthChoices(5).map((item) => item.value)).toEqual(['all', '2', '3', '4', '5', '6']);
    expect(depthChoices(3).map((item) => item.value)).toEqual(['all', '2', '3', '4', '6']);
  });

  it('文案回退不会给出空串', () => {
    expect(depthLabel(null)).toBe('全部');
    expect(depthLabel(4)).toBe('前 4 层');
    expect(depthLabel(9)).toBe('前 9 层');
  });
});

describe('未打开文档根时', () => {
  it('不显示顶栏下拉，显示目录选择', () => {
    prodoc.root = null;
    const wrapper = mountPanel();
    expect(wrapper.find('.prodoc-depth').exists()).toBe(false);
    expect(wrapper.find('.prodoc-picker').exists()).toBe(true);
    wrapper.unmount();
  });
});
