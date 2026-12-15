<script setup lang="ts">
import { computed, ref, watch } from 'vue';
type Point = { x:number; y:number };
type Box = Point & { w:number; h:number; docPath:string };
type Note = Point & { text:string };
type Frame = { title:string; paths:string[] };
const props = defineProps<{ scope?:string; boxes:Box[]; editing:boolean; view:{panX:number;panY:number;zoom:number} }>();
const emit = defineEmits<{move:[paths:Set<string>, dx:number, dy:number]}>();
const root = ref<HTMLElement>();
const active = ref(false), selected = ref(new Set<string>());
const notes = ref<Note[]>([]), frames = ref<Frame[]>([]);
const key = props.scope && `prodoc:marks:1:${props.scope}`;
const failed = ref(!key);
if (key) try {
  const data = JSON.parse(localStorage.getItem(key) || '{}');
  if (Array.isArray(data.notes)) notes.value = data.notes.filter((n:Note) => n && Number.isFinite(n.x) && Number.isFinite(n.y) && typeof n.text === 'string');
  if (Array.isArray(data.frames)) frames.value = data.frames.filter((f:Frame) => f && typeof f.title === 'string' && Array.isArray(f.paths) && f.paths.every(p => typeof p === 'string'));
} catch { failed.value = true; }
watch([notes, frames], () => {
  if (!key) return;
  try {
    localStorage.setItem(key, JSON.stringify({notes:notes.value, frames:frames.value}));
    failed.value = false;
  } catch { failed.value = true; }
}, {deep:true, flush:'sync'});
const transform = computed(() => `translate(${props.view.panX}px,${props.view.panY}px) scale(${props.view.zoom})`);
function point(e:PointerEvent) {
  const rect = root.value!.getBoundingClientRect();
  const {panX,panY,zoom} = props.view;
  return {x:(e.clientX-rect.left-panX)/zoom, y:(e.clientY-rect.top-panY)/zoom};
}
const byPath = computed(() => new Map(props.boxes.map(b => [b.docPath,b])));
const outlines = computed(() => frames.value.map(frame => {
  const members = frame.paths.map(p => byPath.value.get(p)).filter((b):b is Box => !!b);
  if (!members.length) return null;
  const x = Math.min(...members.map(b=>b.x))-14, y = Math.min(...members.map(b=>b.y))-44;
  return {frame, members, x, y, w:Math.max(...members.map(b=>b.x+b.w))-x+14, h:Math.max(...members.map(b=>b.y+b.h))-y+14};
}));
function style(b:Point & {w?:number;h?:number}) {
  return {left:`${b.x}px`,top:`${b.y}px`,width:b.w===undefined?undefined:`${b.w}px`,height:b.h===undefined?undefined:`${b.h}px`};
}
function addNote() {
  const {panX,panY,zoom} = props.view;
  notes.value.push({x:(root.value!.clientWidth/2-panX)/zoom-90,y:(root.value!.clientHeight/2-panY)/zoom-60,text:''});
}
function group() {
  const paths = [...selected.value];
  if (paths.length < 2) return;
  frames.value.push({title:`分组 ${frames.value.length+1}`,paths});
  reset();
}
const drag = ref<{id:number; start:Point; end:Point; kind:'select'|'move'|'note'; note?:Note; append:boolean}>();
function reset() { drag.value=undefined; selected.value.clear(); active.value=false; }
watch(() => props.editing, reset);
watch(byPath, map => { for (const path of selected.value) if (!map.has(path)) selected.value.delete(path); });
function begin(e:PointerEvent, note?:Note, members?:Box[]) {
  if (e.button!==0 || drag.value || !props.editing) return;
  const start=point(e);
  let kind:'select'|'move'|'note' = 'select';
  if (note) kind='note';
  else if (members) {
    if (members.length<2) return;
    selected.value=new Set(members.map(b=>b.docPath)); active.value=true; kind='move';
  } else {
    const hit=props.boxes.findLast(b=>start.x>=b.x && start.x<=b.x+b.w && start.y>=b.y && start.y<=b.y+b.h);
    if (hit) {
      const path=hit.docPath;
      if (e.shiftKey && selected.value.has(path)) { selected.value.delete(path); return; }
      if (!e.shiftKey && !selected.value.has(path)) selected.value.clear();
      selected.value.add(path); kind='move';
    }
  }
  root.value!.focus({preventScroll:true});
  root.value!.setPointerCapture?.(e.pointerId);
  drag.value={id:e.pointerId,start,end:start,kind,note,append:e.shiftKey};
}
const delta=computed(()=>{
  const d=drag.value;
  return d ? {x:Math.round(d.end.x-d.start.x),y:Math.round(d.end.y-d.start.y)} : {x:0,y:0};
});
const area=computed(()=>{
  const d=drag.value;
  if (d?.kind!=='select') return;
  return {x:Math.min(d.start.x,d.end.x),y:Math.min(d.start.y,d.end.y),w:Math.abs(d.end.x-d.start.x),h:Math.abs(d.end.y-d.start.y)};
});
function update(e:PointerEvent) { if (drag.value?.id===e.pointerId) drag.value.end=point(e); }
function finish(e:PointerEvent) {
  const d=drag.value;
  if (!d || d.id!==e.pointerId) return;
  update(e);
  const a=area.value, {x,y}=delta.value;
  if (a) {
    if (!d.append) selected.value.clear();
    for (const b of props.boxes) if (b.x<a.x+a.w && b.y<a.y+a.h && b.x+b.w>a.x && b.y+b.h>a.y) selected.value.add(b.docPath);
  } else if (Math.hypot(x,y)*props.view.zoom>=3) {
    if (d.note) Object.assign(d.note,{x:d.note.x+x,y:d.note.y+y});
    else emit('move',new Set(selected.value),x,y);
  }
  drag.value=undefined;
}
function offset(moving:boolean) {return moving ? `translate(${delta.value.x}px,${delta.value.y}px)` : '';}
</script>
<template>
  <div ref="root" class="marks" tabindex="-1" @pointermove="update" @pointerup="finish" @pointercancel="drag=undefined" @lostpointercapture="drag=undefined" @keydown.esc.stop="reset">
    <div v-if="active" class="surface" @pointerdown.prevent="begin($event)" />
    <div class="world" :style="{transform}">
      <template v-for="(item,i) in outlines" :key="i">
        <div v-if="item" class="frame" :style="style(item)">
          <header :class="{editable:editing}">
            <button v-if="editing" title="拖动整组" :disabled="item.members.length!==item.frame.paths.length" @pointerdown.prevent="begin($event,undefined,item.members)">移动</button>
            <input v-if="editing" v-model="item.frame.title" aria-label="分组名称" maxlength="50" @keydown.stop />
            <span v-else>{{item.frame.title}}</span>
            <button v-if="editing" @click="frames.splice(i,1)">解散</button>
          </header>
        </div>
      </template>
      <div v-for="(note,i) in notes" :key="i" class="note" :style="[style(note),{transform:offset(drag?.note===note)}]">
        <header :class="{editable:editing}"><strong @pointerdown.prevent="begin($event,note)">便签</strong><button v-if="editing" @click="notes.splice(i,1)">删除</button></header>
        <textarea v-model="note.text" :readonly="!editing" aria-label="便签内容" placeholder="写点什么…" @keydown.stop />
      </div>
      <template v-for="path in selected" :key="path"><div v-if="byPath.has(path)" class="outline" :style="[style(byPath.get(path)!),{transform:offset(drag?.kind==='move')}]" /></template>
      <div v-if="area" class="outline" :style="style(area)" />
    </div>
    <div v-if="editing" class="tools">
      <button :aria-pressed="active" @click="active?reset():active=true">框选{{active?` ${selected.size}`:''}}</button>
      <button v-if="active" :disabled="selected.size<2" @click="group">分组</button>
      <button @click="addNote">添加便签</button>
      <small>{{failed?'标注未持久保存':active?'Shift 加选 · 拖动选中项':'标注仅本机'}}</small>
    </div>
  </div>
</template>
<style scoped>
.marks,.surface {position:absolute;inset:0;pointer-events:none;outline:none;z-index:19;font-size:12px}
.surface {pointer-events:auto;cursor:crosshair;touch-action:none;z-index:0}
.world {position:absolute;transform-origin:0 0;left:0;top:0}
.tools,.note,.frame,.outline {position:absolute;box-sizing:border-box;border-radius:10px}
.tools,.note,header.editable {pointer-events:auto}
.tools,header {display:flex;align-items:center;gap:4px;padding:4px}
.tools {left:10px;top:10px;max-width:calc(100% - 110px);flex-wrap:wrap;background:var(--nm-bg-color,#eee);color:var(--nm-text-primary,#333);box-shadow:0 2px 10px #0002}
button,input,textarea {color:inherit;font:inherit;border:0;background:transparent;min-width:0}
button {cursor:pointer;border-radius:6px;padding:5px}button:disabled{opacity:.45;cursor:default}
button:hover,button[aria-pressed=true] {background:#668bdf38}
.frame {border:2px dashed #618ae0}.frame header {background:var(--nm-bg-color,#eee);color:var(--nm-text-primary,#333);border-radius:8px}
input,strong {flex:1}.outline {border:2px solid #4184ec;background:#4184ec26}
.note {background:#fff1af;color:#493808;box-shadow:0 3px 12px #0002;width:180px;padding:4px}
textarea {width:100%;height:84px;box-sizing:border-box;resize:none}
.editable strong,.frame button:first-child {cursor:move;touch-action:none}
</style>
