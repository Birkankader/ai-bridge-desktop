/** Apply density without moving the message currently being read. */
export function applyDensity(value: unknown): void {
  const comfortable = value === 'comfortable';
  if (document.documentElement.classList.contains('comfortable-density') === comfortable) return;
  const scroll = document.querySelector<HTMLElement>('[data-chat-scroll]');
  const top = scroll?.getBoundingClientRect().top ?? 0;
  const anchor = scroll && Array.from(scroll.querySelectorAll<HTMLElement>('[data-message-uuid]'))
    .find(element => element.getBoundingClientRect().bottom > top);
  const before = anchor?.getBoundingClientRect().top;
  document.documentElement.classList.toggle('comfortable-density', comfortable);
  if (scroll && anchor && before !== undefined) scroll.scrollTop += anchor.getBoundingClientRect().top - before;
}
