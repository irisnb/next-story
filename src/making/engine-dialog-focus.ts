/** Keep native dialog/Escape semantics; only wrap Tab at the modal boundary. */
export function keepDialogTabFocus(dialog: HTMLDialogElement): void {
  dialog.addEventListener("keydown", event => {
    if (event.key !== "Tab" || event.defaultPrevented || !dialog.open) return;
    // Nested native dialogs own their keyboard events, even when mounted under this one.
    if ((event.target as Element).closest('dialog') !== dialog) return;
    const items = Array.from(dialog.querySelectorAll<HTMLElement>('button, input, textarea, select, a[href], summary, [tabindex]'))
      .filter(el => el.tabIndex >= 0 && !el.matches(':disabled') && !el.closest('[hidden], [inert]') && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden');
    const first = items[0], last = items[items.length - 1];
    if (!first) { event.preventDefault(); dialog.focus(); return; }
    if (event.shiftKey && (document.activeElement === first || document.activeElement === dialog)) { event.preventDefault(); last.focus(); }
    else if (!event.shiftKey && (document.activeElement === last || document.activeElement === dialog)) { event.preventDefault(); first.focus(); }
  });
}
