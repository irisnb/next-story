import type { EngineLibrary, EnginePreset } from './engine-api.ts';

/** Edits an ordered ID list; unchecking never deletes a card. */
export function mountPresetEditor(dialog: HTMLDialogElement, library: EngineLibrary, preset: EnginePreset | null, save: (name: string, ids: string[]) => Promise<void>): void {
  const body = dialog.querySelector('.engine-dialog-body')!;
  const name = document.createElement('input'); name.value = preset?.name || ''; name.setAttribute('aria-label', '预设名称');
  if (!preset) { const label = document.createElement('label'); label.textContent = '预设名称'; label.append(name); body.append(label); }
  const note = document.createElement('p'); note.textContent = '勾选卡片组成预设。取消勾选只移出名单，不删除卡片。上下移动只调整同类卡的发送顺序；保存不会启用预设。'; body.append(note);
  let ids = [...(preset?.card_ids || [])];
  const list = document.createElement('div'); list.className = 'engine-preset-editor'; body.append(list);
  function draw(focus?: string): void {
    list.replaceChildren();
    for (const slot of ['posture', 'requirement'] as const) {
      const section = document.createElement('section'); const heading = document.createElement('h3'); heading.textContent = slot === 'posture' ? '说法卡' : '做法卡'; section.append(heading);
      const selected = ids.map(id => library.cards.find(c => c.id === id)).filter(c => c?.slot_type === slot);
      const cards = [...selected, ...library.cards.filter(c => c.slot_type === slot && !ids.includes(c.id))];
      for (const card of cards) {
        if (!card) continue;
        const row = document.createElement('div'); row.className = 'engine-preset-row';
        const label = document.createElement('label'); const check = document.createElement('input'); check.type = 'checkbox'; check.checked = ids.includes(card.id); check.dataset.presetCheck = card.id;
        check.addEventListener('change', () => { ids = check.checked ? [...ids, card.id] : ids.filter(id => id !== card.id); draw(card.id); });
        label.append(check, document.createTextNode(card.name)); row.append(label);
        if (check.checked) for (const [text, delta] of [['上移', -1], ['下移', 1]] as const) {
          const button = document.createElement('button'); button.type = 'button'; button.textContent = text; button.setAttribute('aria-label', `${text} ${card.name}`);
          const peer = selected[selected.findIndex(c => c?.id === card.id) + delta]; button.disabled = !peer;
          button.addEventListener('click', () => { if (!peer) return; const a = ids.indexOf(card.id), b = ids.indexOf(peer.id); [ids[a], ids[b]] = [ids[b], ids[a]]; draw(card.id); }); row.append(button);
        }
        section.append(row);
      }
      if (!cards.length) { const empty = document.createElement('p'); empty.textContent = '尚无此类卡片。可关闭后从卡片库创建。'; section.append(empty); }
      list.append(section);
    }
    if (focus) Array.from(list.querySelectorAll<HTMLInputElement>('input')).find(el => el.dataset.presetCheck === focus)?.focus();
  }
  const error = document.createElement('p'); error.setAttribute('role', 'alert'); body.append(error);
  const submit = document.createElement('button'); submit.type = 'button'; submit.textContent = preset ? '保存名单' : '创建预设'; body.append(submit);
  let busy = false;
  dialog.addEventListener('cancel', e => { if (busy) e.preventDefault(); });
  submit.addEventListener('click', () => {
    if (busy) return;
    if (!name.value.trim()) { error.textContent = '请填写预设名称。'; name.focus(); return; }
    busy = true; dialog.querySelectorAll<HTMLButtonElement | HTMLInputElement>('button,input').forEach(el => { el.disabled = true; });
    void save(name.value.trim(), [...ids]).then(() => dialog.close()).catch(e => {
      error.textContent = `未保存：${e instanceof Error ? e.message : String(e)}。当前选择已保留。`;
    }).finally(() => { busy = false; if (dialog.isConnected) { dialog.querySelectorAll<HTMLButtonElement | HTMLInputElement>('button,input').forEach(el => { el.disabled = false; }); draw(); } });
  });
  draw(); if (!preset) name.focus();
}
