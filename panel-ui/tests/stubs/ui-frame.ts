//! `@echolab-auto/ui-frame` 的测试替身（只有渲染器冒烟测试用）。
//!
//! 渲染器是 vendored dist，运行期依赖面板 import map 提供的这套组件。要让它在
//! node 里真挂载起来，缺的正是模块**解析**（`vi.mock` 不管这个），所以走 alias。
//!
//! 替身故意保持极简：画布/弹层只要能渲染 slot 就行。渲染器对它们的调用**全部**
//! 带可选链（`Yn.value?.fit?.()`），缺方法不会崩——这让我们能在一个没有真实画布
//! 的环境里验证「渲染器自己的逻辑跑得通」，正是删改 vendored 代码后最需要的信号。

import { defineComponent, h } from 'vue';

const slotBox = (name: string) =>
  defineComponent({
    name,
    setup(_, { slots }) {
      return () => h('div', { class: `stub-${name}` }, slots.default?.());
    },
  });

export const NeumorphismBadge = slotBox('NeumorphismBadge');
export const NeumorphismCanvas = slotBox('NeumorphismCanvas');
export const NeumorphismModal = slotBox('NeumorphismModal');
export const NeumorphismPopover = slotBox('NeumorphismPopover');

export const NeumorphismThemeToggle = defineComponent({
  name: 'NeumorphismThemeToggle',
  setup() {
    return () => h('button', { class: 'stub-theme-toggle' });
  },
});

/**
 * 图标替身：渲染成**真的 svg**。
 *
 * 为什么不返一个空 div：vendored 渲染器把 emoji 换成图标后，「图标有没有真的
 * 画出来」是冒烟测试唯一的信号。替身若渲染空节点，`名 = undefined`（漏导出）
 * 与「正常渲染」在 DOM 上完全一样（都是一个空注释），那条断言就白写了。
 *
 * 几何不在这里：它属于 ui-frame 注册表，替身给的只是一根占位线。
 */
export const NeumorphismIcon = defineComponent({
  name: 'NeumorphismIcon',
  props: { name: { type: String, default: 'close' }, size: { type: [String, Number], default: 'sm' } },
  setup(props) {
    return () =>
      h(
        'svg',
        {
          class: 'nm-icon',
          'data-icon': props.name,
          width: 14,
          height: 14,
          viewBox: '0 0 24 24',
          'aria-hidden': 'true',
        },
        [h('path', { d: 'M0 0h24v24H0z' })],
      );
  },
});

export const NeumorphismToastProvider = defineComponent({
  name: 'NeumorphismToastProvider',
  setup(_, { slots, expose }) {
    const addToast = (): number => 0;
    expose({ addToast });
    return () => h('div', { class: 'stub-toast-provider' }, slots.default?.());
  },
});

/** 渲染器只取 `theme`，取不到就当亮色。 */
export function useTheme() {
  return { theme: { value: 'light' } };
}

/** 恒假：让「触屏分支」在测试里不生效。 */
export function useTouchDevice() {
  return false;
}
