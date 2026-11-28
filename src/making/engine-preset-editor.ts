import type { CardCurrent, EngineLibrary, EnginePreset } from "./engine-api.ts";

/** Edits an ordered ID list; supports single-slot picker with search, selected-first sorting, and create-and-attach. */
export function mountPresetEditor(
  dialog: HTMLDialogElement,
  library: EngineLibrary,
  preset: EnginePreset | null,
  save: (name: string, ids: string[]) => Promise<void>,
  options: {
    slot?: CardCurrent["slot_type"];
    onCreateAndAttach?: (slot: CardCurrent["slot_type"]) => void;
  } = {},
): void {
  const body = dialog.querySelector(".engine-dialog-body")!;
  body.replaceChildren();

  const name = document.createElement("input");
  name.type = "text";
  name.value = preset?.name || "";
  name.placeholder = "例如：毒舌审稿搭档";
  name.setAttribute("aria-label", "预设名称");
  if (!preset) {
    const label = document.createElement("label");
    label.className = "engine-picker-field";
    const cap = document.createElement("span");
    cap.textContent = "预设名称";
    label.append(cap, name);
    body.append(label);
  }

  const slotFilter = options.slot;
  const search = document.createElement("input");
  search.type = "search";
  search.className = "engine-picker-search";
  search.placeholder = slotFilter
    ? `搜索${slotFilter === "posture" ? "说法卡" : "做法卡"}（已选置顶）…`
    : "搜索卡片名称（已选置顶）…";
  search.setAttribute("aria-label", "搜索卡片名称");
  body.append(search);

  let ids = [...(preset?.card_ids || [])];
  const list = document.createElement("div");
  list.className = "engine-preset-editor";
  body.append(list);

  function draw(focus?: string): void {
    list.replaceChildren();
    const keyword = search.value.trim().toLowerCase();
    const slots: Array<CardCurrent["slot_type"]> = slotFilter ? [slotFilter] : ["posture", "requirement"];
    for (const slot of slots) {
      const section = document.createElement("section");
      if (!slotFilter) {
        const heading = document.createElement("h3");
        heading.textContent = slot === "posture" ? "说法卡" : "做法卡";
        section.append(heading);
      }
      const selected = ids
        .map(id => library.cards.find(c => c.id === id))
        .filter((c): c is CardCurrent => !!c && c.slot_type === slot);
      const unselected = library.cards.filter(c => c.slot_type === slot && !ids.includes(c.id));
      const cards = [...selected, ...unselected].filter(c => !keyword || c.name.toLowerCase().includes(keyword));
      for (const card of cards) {
        const row = document.createElement("div");
        row.className = "engine-preset-row";
        const label = document.createElement("label");
        const check = document.createElement("input");
        check.type = "checkbox";
        check.checked = ids.includes(card.id);
        check.dataset.presetCheck = card.id;
        check.addEventListener("change", () => {
          ids = check.checked ? [...ids, card.id] : ids.filter(id => id !== card.id);
          draw(card.id);
        });
        label.append(check, document.createTextNode(card.name));
        row.append(label);
        if (check.checked) {
          for (const [text, delta] of [["上移", -1], ["下移", 1]] as const) {
            const button = document.createElement("button");
            button.type = "button";
            button.className = "btn-quiet";
            button.textContent = text;
            button.setAttribute("aria-label", `${text} ${card.name}`);
            const peer = selected[selected.findIndex(c => c.id === card.id) + delta];
            button.disabled = !peer;
            button.addEventListener("click", () => {
              if (!peer) return;
              const a = ids.indexOf(card.id), b = ids.indexOf(peer.id);
              [ids[a], ids[b]] = [ids[b], ids[a]];
              draw(card.id);
            });
            row.append(button);
          }
        }
        section.append(row);
      }
      if (!cards.length) {
        const empty = document.createElement("p");
        empty.className = "engine-picker-empty";
        empty.textContent = keyword ? "没有匹配的卡片。" : "尚无此类卡片，可直接点击下方新建。";
        section.append(empty);
      }
      list.append(section);
    }
    if (focus) {
      Array.from(list.querySelectorAll<HTMLInputElement>("input")).find(el => el.dataset.presetCheck === focus)?.focus();
    }
  }

  search.addEventListener("input", () => draw());

  const error = document.createElement("p");
  error.setAttribute("role", "alert");
  body.append(error);

  const foot = document.createElement("div");
  foot.className = "engine-picker-foot";
  if (slotFilter && options.onCreateAndAttach) {
    const createBtn = document.createElement("button");
    createBtn.type = "button";
    createBtn.className = "btn-quiet";
    createBtn.textContent = `＋ 新建${slotFilter === "posture" ? "说法卡" : "做法卡"}并加入`;
    createBtn.addEventListener("click", () => {
      dialog.close();
      options.onCreateAndAttach!(slotFilter);
    });
    foot.append(createBtn);
  }
  const submit = document.createElement("button");
  submit.type = "button";
  submit.className = "btn-primary";
  submit.textContent = preset ? "完成" : "创建预设";
  foot.append(submit);
  body.append(foot);

  let busy = false;
  dialog.addEventListener("cancel", e => { if (busy) e.preventDefault(); });
  submit.addEventListener("click", () => {
    if (busy) return;
    if (!preset && !name.value.trim()) {
      error.textContent = "请填写预设名称。";
      name.focus();
      return;
    }
    busy = true;
    dialog.querySelectorAll<HTMLButtonElement | HTMLInputElement>("button,input").forEach(el => { el.disabled = true; });
    void save((preset?.name || name.value).trim(), [...ids])
      .then(() => dialog.close())
      .catch(e => {
        error.textContent = `未保存：${e instanceof Error ? e.message : String(e)}。当前选择已保留。`;
      })
      .finally(() => {
        busy = false;
        if (dialog.isConnected) {
          dialog.querySelectorAll<HTMLButtonElement | HTMLInputElement>("button,input").forEach(el => { el.disabled = false; });
          draw();
        }
      });
  });

  draw();
  if (!preset) name.focus();
  else search.focus();
}
