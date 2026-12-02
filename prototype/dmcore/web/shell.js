(function () {
  const OPEN_MS = 120;
  const CLOSE_MS = 280;
  const nav = document.querySelector("nav.modes");
  if (!nav) return;

  let current = null;
  let last = null;
  let openTimer = 0;
  let closeTimer = 0;

  function facing(sub, from) {
    const r = sub.getBoundingClientRect();
    if (from.x <= r.left + r.width / 2) {
      return [{ x: r.left, y: r.top }, { x: r.left, y: r.bottom }];
    }
    return [{ x: r.right, y: r.top }, { x: r.right, y: r.bottom }];
  }

  function inTriangle(p, a, b, c) {
    const side = (p1, p2, p3) => (p2.x - p1.x) * (p3.y - p1.y) - (p2.y - p1.y) * (p3.x - p1.x);
    const d1 = side(p, a, b);
    const d2 = side(p, b, c);
    const d3 = side(p, c, a);
    const neg = d1 < 0 || d2 < 0 || d3 < 0;
    const pos = d1 > 0 || d2 > 0 || d3 > 0;
    return !(neg && pos);
  }

  function closeAll() {
    nav.querySelectorAll(".item.open").forEach((item) => {
      item.classList.remove("open");
      const sub = item.querySelector(".sub");
      if (sub) sub.hidden = true;
    });
    current = null;
  }

  function open(item) {
    if (current === item) return;
    closeAll();
    const sub = item.querySelector(".sub");
    if (!sub) return;
    item.classList.add("open");
    sub.hidden = false;
    current = item;
  }

  nav.addEventListener("pointermove", (event) => {
    const point = { x: event.clientX, y: event.clientY };
    const item = event.target.closest(".item");
    if (current && last) {
      const sub = current.querySelector(".sub");
      if (sub && !sub.hidden) {
        const [top, bottom] = facing(sub, last);
        if (inTriangle(point, last, top, bottom)) {
          clearTimeout(openTimer);
          clearTimeout(closeTimer);
          return;
        }
      }
    }
    last = point;
    clearTimeout(closeTimer);
    if (!item) {
      closeTimer = setTimeout(closeAll, CLOSE_MS);
      return;
    }
    if (item !== current) {
      clearTimeout(openTimer);
      openTimer = setTimeout(() => open(item), OPEN_MS);
    }
  });

  nav.addEventListener("pointerleave", () => {
    clearTimeout(openTimer);
    closeTimer = setTimeout(closeAll, CLOSE_MS);
  });

  nav.addEventListener("focusin", (event) => {
    const item = event.target.closest(".item");
    if (item) open(item);
  });

  nav.addEventListener("focusout", (event) => {
    if (!nav.contains(event.relatedTarget)) {
      closeTimer = setTimeout(closeAll, CLOSE_MS);
    }
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeAll();
  });
})();
