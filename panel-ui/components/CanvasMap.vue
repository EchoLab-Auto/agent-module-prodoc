<script setup lang="ts">
import { computed, ref } from 'vue';

type Box = { x: number; y: number; w: number; h: number; docPath: string };
type Canvas = {
  getView(): { zoom: number; panX: number; panY: number };
  getViewportRect(): DOMRect | null;
  panBy(dx: number, dy: number): void;
};
const props = defineProps<{ boxes: Box[]; canvas: () => Canvas | null }>();
const open = ref(false);
const bounds = computed(() => {
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
  for (const b of props.boxes) {
    left = Math.min(left, b.x);
    top = Math.min(top, b.y);
    right = Math.max(right, b.x + b.w);
    bottom = Math.max(bottom, b.y + b.h);
  }
  return `${left - 12} ${top - 12} ${right - left + 24} ${bottom - top + 24}`;
});
function center(x: number, y: number) {
  const canvas = props.canvas();
  const rect = canvas?.getViewportRect?.();
  if (!canvas || !rect?.width || !rect.height) return;
  const { zoom, panX, panY } = canvas.getView();
  canvas.panBy(rect.width / 2 - x * zoom - panX, rect.height / 2 - y * zoom - panY);
}
function jump(event: MouseEvent) {
  const svg = event.currentTarget as SVGSVGElement;
  const matrix = svg.getScreenCTM();
  if (!matrix) return;
  const point = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
  center(point.x, point.y);
}
</script>

<template>
  <aside v-if="boxes.length" class="pd-map" @keydown.esc.stop="open = false" @pointerdown.stop @click.stop>
    <button type="button" :aria-expanded="open" @click="open = !open">{{ open ? '收起小地图' : '小地图' }}</button>
    <svg v-if="open" :viewBox="bounds" aria-label="点击节点或空白处移动画布" @click="jump">
      <rect v-for="box in boxes" :key="box.docPath" :x="box.x" :y="box.y" :width="box.w" :height="box.h"
        rx="8" role="button" tabindex="0" :aria-label="`定位 ${box.docPath}`"
        @click.stop="center(box.x + box.w / 2, box.y + box.h / 2)"
        @keydown.enter.stop.prevent="center(box.x + box.w / 2, box.y + box.h / 2)"
        @keydown.space.stop.prevent="center(box.x + box.w / 2, box.y + box.h / 2)">
        <title>{{ box.docPath }}</title>
      </rect>
    </svg>
  </aside>
</template>

<style scoped>
.pd-map { position:absolute; top:10px; right:10px; z-index:22; max-width:45%; border-radius:12px; background:var(--nm-bg-color,#eee); color:var(--nm-text-primary,#333); box-shadow:0 2px 10px #0002; overflow:hidden }
button { display:block; margin-left:auto; background:none; color:inherit; border:0; padding:8px 12px; cursor:pointer; font-size:12px }
svg { display:block; width:180px; max-width:100%; height:110px; cursor:crosshair; background:#8881 }
rect { fill:currentColor; opacity:.45; cursor:pointer }
rect:hover, rect:focus-visible { opacity:1; stroke:var(--nm-primary-color,#7793ef); stroke-width:2; vector-effect:non-scaling-stroke }
</style>
