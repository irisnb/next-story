import test from 'node:test';
import assert from 'node:assert/strict';
import { Window } from 'happy-dom';
import { keepDialogTabFocus } from '../src/making/engine-dialog-focus.ts';

for (const candidate of [false, true]) test(`modal Tab wraps both boundaries with candidate=${candidate}, leaves Escape/native nesting intact`, () => {
  const w = new Window(); const before = { document: globalThis.document, getComputedStyle: globalThis.getComputedStyle };
  Object.assign(globalThis, { document: w.document, getComputedStyle: w.getComputedStyle.bind(w) });
  try {
    const d = document.createElement('dialog');
    d.innerHTML = `<button>关闭</button><div tabindex="0">转录</div><textarea></textarea><button>发送</button><button>起草</button><button hidden>取消</button><button ${candidate ? '' : 'hidden'}>核对候选</button>`;
    document.body.append(d);
    d.querySelectorAll<HTMLElement>('*').forEach(el => { el.getClientRects = () => [{ width: 10 }] as unknown as DOMRectList; });
    keepDialogTabFocus(d); d.showModal();
    const buttons = d.querySelectorAll('button'), first = buttons[0], last = buttons[candidate ? 4 : 2];
    const key = (el: HTMLElement, name: string, shiftKey = false) => { const event = new w.KeyboardEvent('keydown', { key: name, shiftKey, bubbles: true, cancelable: true }); el.dispatchEvent(event as unknown as Event); return event.defaultPrevented; };
    last.focus(); assert.equal(key(last, 'Tab'), true); assert.equal(document.activeElement, first);
    assert.equal(key(first, 'Tab', true), true); assert.equal(document.activeElement, last);
    assert.equal(key(last, 'Escape'), false);
    const nested = document.createElement('dialog'); nested.innerHTML = '<button>取消</button><button>确认</button>'; d.append(nested);
    nested.querySelectorAll<HTMLElement>('button').forEach(el => { el.getClientRects = () => [{ width: 10 }] as unknown as DOMRectList; });
    keepDialogTabFocus(nested); nested.showModal();
    const nestedLast = nested.querySelectorAll('button')[1]; nestedLast.focus(); key(nestedLast, 'Tab');
    assert.equal(document.activeElement, nested.querySelector('button')); nested.close();
  } finally { Object.assign(globalThis, before); void w.happyDOM.close(); }
});
