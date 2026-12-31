// Slides one thumb between the buttons of a .segments group.
export function segments(group: HTMLElement) {
  const thumb = document.createElement('span');
  thumb.className = 'thumb';
  thumb.setAttribute('aria-hidden', 'true');
  const active = () => group.querySelector<HTMLElement>('[aria-pressed="true"], [aria-current]');
  function place() {
    const item = active();
    thumb.hidden = !item?.offsetWidth;
    if (!item) return;
    thumb.style.width = item.offsetWidth + 'px';
    thumb.style.transform = 'translateX(' + item.offsetLeft + 'px)';
  }
  new ResizeObserver(place).observe(group);
  new MutationObserver(place).observe(group, {
    subtree: true,
    attributeFilter: ['aria-pressed', 'aria-current'],
  });
  group.append(thumb);
  group.classList.add('ready');
  place();
}
