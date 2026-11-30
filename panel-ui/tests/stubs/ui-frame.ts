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
