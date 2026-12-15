// @vitest-environment happy-dom
import { mount } from '@vue/test-utils';
import { expect, it } from 'vitest';
import CanvasMarks from '../components/CanvasMarks.vue';

it('缩放平移后反向框选，移动保持同一偏移，分组与便签按根隔离', async () => {
  const props = { editing:true, view:{ zoom:2,panX:50,panY:30 },
    boxes:[0,100,300].map(x=>({x,y:0,w:60,h:40,docPath:`${x}.md`})) };
  const open = (scope:string) => mount(CanvasMarks,{props:{...props,scope}});
  const w=open('one');
  await w.get('button').trigger('click');
  const drag=async (x:number,y:number,a:number,b:number)=>{
    await w.get('.surface').trigger('pointerdown',{button:0,clientX:x,clientY:y,pointerId:1});
    await w.get('.marks').trigger('pointerup',{clientX:a,clientY:b,pointerId:1});
  };
  await drag(400,120,40,20);
  expect(w.findAll('.outline')).toHaveLength(2);
  await drag(70,50,100,40);
  expect(w.emitted('move')).toEqual([[new Set(['0.md','100.md']),15,-5]]);
  await w.findAll('.tools button')[1].trigger('click');
  await w.get('input').setValue('接口');
  await w.findAll('.tools button')[1].trigger('click');
  await w.get('textarea').setValue('待确认');
  w.unmount();
  const other=open('two');
  expect(other.find('.note,.frame').exists()).toBe(false);
  other.unmount();
  const restored=open('one');
  expect(restored.get('input').element.value).toBe('接口');
  expect(restored.get('textarea').element.value).toBe('待确认');
  restored.unmount();
});
