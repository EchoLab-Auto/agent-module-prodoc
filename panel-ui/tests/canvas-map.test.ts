// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import CanvasMap from '../components/CanvasMap.vue';

it('缩放和平移后点击负坐标节点，按节点中心定位', async () => {
  const panBy = vi.fn();
  const canvas = () => ({ getView: () => ({ zoom: 2, panX: 30, panY: -20 }),
    getViewportRect: () => new DOMRect(10, 50, 800, 600), panBy });
  const map = mount(CanvasMap, { props: { canvas, boxes: [{ x: -120, y: 50, w: 100, h: 40, docPath: 'a.md' }] } });
  await map.get('button').trigger('click');
  expect(map.get('svg').attributes('viewBox')).toBe('-132 38 124 64');
  await map.get('rect').trigger('click');
  expect(panBy).toHaveBeenCalledWith(510, 180);
  await map.get('rect').trigger('keydown', { key: 'Escape' });
  expect(map.find('svg').exists()).toBe(false);
  map.unmount();
});
