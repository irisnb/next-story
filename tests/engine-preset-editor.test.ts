import test from 'node:test';
import assert from 'node:assert/strict';
import {Window} from 'happy-dom';
import {mountPresetEditor} from '../src/making/engine-preset-editor.ts';
import type {EngineLibrary} from '../src/making/engine-api.ts';
import {HELP_FAQ_ITEMS} from '../src/help-faq-items.ts';

test('preset selection changes only IDs, reorders within type, retains selection on failure', async () => {
  const w = new Window(); const before = globalThis.document; Object.assign(globalThis, {document:w.document});
  const library: EngineLibrary = {cards: ['a','b','c'].map((id,i)=>({id,name:id,slot_type:i===1?'requirement':'posture',body:'原文',created_at:'',updated_at:''})),presets:[],active_preset_id:null,warnings:[]};
  const baseline = structuredClone(library);
  let result: string[] = [];
  try {
    const d=document.createElement('dialog');d.innerHTML='<div class="engine-dialog-body"></div>';document.body.append(d);d.showModal();
    mountPresetEditor(d,library,{id:'p',name:'预设',card_ids:['a','b','c']},async(_name,ids)=>{result=ids;throw Error('名单冲突');});
    d.querySelector<HTMLButtonElement>('[aria-label="上移 c"]')!.click();
    const check=d.querySelector<HTMLInputElement>('[data-preset-check=b]')!;check.checked=false;check.dispatchEvent(new w.Event('change') as unknown as Event);
    Array.from(d.querySelectorAll('button')).find(b=>b.textContent==='保存名单')!.click();await new Promise(r=>setTimeout(r,0));
    assert.deepEqual(result,['c','a']);assert.deepEqual(library,baseline);assert.match(d.textContent!,/名单冲突/);assert.equal(d.open,true);
    assert.equal(d.querySelector<HTMLInputElement>('[data-preset-check=b]')!.checked,false);
  } finally {Object.assign(globalThis,{document:before});await w.happyDOM.close();}
});

test('FAQ explains independent cards and presets rather than whole-preset versions',()=>{
  assert.match(HELP_FAQ_ITEMS[0].answer,/独立卡片/);
  assert.match(HELP_FAQ_ITEMS[9].answer,/根据|修改卡片/);
  assert.match(HELP_FAQ_ITEMS[9].answer,/删预设只删组合/);
  assert.doesNotMatch(HELP_FAQ_ITEMS[9].answer,/保存会产生新版本|调整对话/);
});
