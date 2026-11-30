//! `@echolab-auto/ui-frame/doc` 的测试替身（只有渲染器冒烟测试用）。
//!
//! 渲染器把正文查看/编辑、流程图、Markdown 渲染都委托给这几个组件。替身同样只
//! 渲染 slot：冒烟测试关心的是「渲染器的图逻辑能不能跑完」，不是这些内嵌面板。

import { defineComponent, h } from 'vue';

const Empty = (name: string) =>
  defineComponent({
    name,
    setup() {
      return () => h('div', { class: `stub-${name}` });
    },
  });

export const DocFlowCanvas = Empty('DocFlowCanvas');
export const DocViewer = Empty('DocViewer');
export const MarkdownEditor = Empty('MarkdownEditor');
export const MarkdownRenderer = Empty('MarkdownRenderer');

/** 渲染器用它写流程图节点坐标；测试里不需要真写盘。 */
export function writeFlowNodePosition(): void {}
