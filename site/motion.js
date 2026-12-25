// Page motion. Glint operates its own page: it scans the hero, then its pointer clicks through the sections.
// It uses $, $$ and reduced from main.js. The styles are in motion.css. Nothing moves while the page rests.
const still = reduced.matches;
reduced.addEventListener('change', () => location.reload());

const clamp = (n, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, n));
const mix = (a, b, t) => a + (b - a) * t;
const make = (cls, parent, text = '') => {
  const el = document.createElement('span');
  el.className = cls;
  el.textContent = text;
  parent.append(el);
  return el;
};

/** Puts each word in a span. Links and code stay whole. */
function split(el, cls) {
  const words = [];
  [...el.childNodes].forEach((node) => {
    if (node.nodeType !== 3) {
      if (node.nodeName !== 'BR') { node.classList.add(cls); words.push(node); }
      return;
    }
    const parts = node.textContent.split(/(\s+)/).filter(Boolean).map((part) => {
      if (!part.trim()) return ' ';
      const outer = document.createElement('span');
      outer.className = cls;
      make('w', outer, part);
      words.push(outer);
      return outer;
    });
    node.replaceWith(...parts);
  });
  words.forEach((w, n) => w.style.setProperty('--n', n));
  return words;
}

function start() {
  const root = document.documentElement;
  root.classList.add('moves');

  /* Blocks that enter once */

  const enter = new IntersectionObserver((list) => list.forEach((e) => {
    if (!e.isIntersecting) return;
    e.target.classList.add('in');
    enter.unobserve(e.target);
  }), { rootMargin: '0px 0px -12% 0px' });
  const moves = (sel, kind) => $$(sel).forEach((el) => {
    el.style.setProperty('--n', [...el.parentElement.children].indexOf(el) % 8);
    el.classList.add('mo');
    if (kind) el.classList.add(kind);
    enter.observe(el);
  });
  $$('.provs li').forEach((el, n) => el.style.setProperty('--n', n));
  $$('h1, main h2:not(.vh)').forEach((h) => { split(h, 'word'); h.classList.add('lines'); enter.observe(h); });
  moves('.after, .agents, .path > h3, .path > p, .install li, .install .cta');
  moves('.sent-list li', 'left');
  moves('.qa > div', 'flip-in');
  moves('.feat:not(.flip) .pic, .flip .feat-t', 'left');
  moves('.feat:not(.flip) .feat-t, .flip .pic', 'right');
  moves('.shot, .drop', 'grow');

  /* Scroll scenes. Each one gets the scroll position and writes transforms. */

  const nav = make('progress', $('.nav'));
  const heroText = $('.hero-t');
  const frame = $('.frame');
  const cards = $$('.feat');
  const reveal = split($('.sub'), 'dim');
  const card = $('.local-card');
  const steps = $$('.install li');
  const giant = $('.giant');
  const letters = [...giant.textContent];
  giant.textContent = '';
  const glyphs = letters.map((c) => make('glyph', giant, c));

  // Two rows of commands move only with the scroll.
  const say = $('.say');
  const words = $$('.say li').map((li) => li.textContent);
  const rows = [words, [...words].reverse()].map((list, n) => {
    const row = document.createElement('div');
    row.className = `row-big r${n}`;
    row.setAttribute('aria-hidden', 'true');
    make('', row, [...list, ...list].join('   /   '));
    n ? say.append(row) : say.prepend(row);
    return row.firstChild;
  });

  let vh = 0, wide = false, deck = false, end = 0;
  const at = {};
  // Layout positions without transforms. They change only with the size of the page.
  const top = (el) => { let y = 0; for (; el; el = el.offsetParent) y += el.offsetTop; return y; };
  function measure() {
    vh = innerHeight;
    wide = innerWidth > 767;
    deck = innerWidth > 900 && vh > 640;
    root.classList.toggle('deck', deck);
    end = root.scrollHeight - vh;
    at.sub = top($('.sub'));
    at.card = top(card);
    at.cardH = card.offsetHeight;
    at.steps = steps.map(top);
    at.say = top(say);
    at.foot = top(giant.parentElement) + giant.parentElement.offsetHeight;
    // a stuck card has another offsetTop, so the cards count from the heading
    const h = $('.how h2');
    let y = top(h) + h.offsetHeight + parseFloat(getComputedStyle(h).marginBottom);
    const gap = parseFloat(getComputedStyle(cards[1]).marginTop);
    at.cards = cards.map((c) => { const here = y; y += c.offsetHeight + gap; return here; });
  }

  function draw(y, speed) {
    nav.style.scale = `${end ? clamp(y / end) : 0} 1`;

    if (y < vh * 1.6) {
      const p = clamp(y / (vh * 0.8));
      heroText.firstElementChild.style.translate = `0 ${p * 120}px`;
      heroText.firstElementChild.style.scale = 1 - p * 0.12;
      heroText.style.setProperty('--fade', 1 - p);
      const f = 1 - clamp(y / (vh * 0.6));
      frame.style.transform = wide ? `perspective(1400px) rotateX(${f * 30}deg) scale(${1 - f * 0.12})` : '';
    }

    cards.forEach((c, n) => {
      if (!deck) { c.style.transform = ''; c.style.setProperty('--shade', 0); return; }
      const come = 1 - clamp((y + vh - at.cards[n]) / (vh * 0.75));
      const next = at.cards[n + 1];
      const gone = next === undefined ? 0 : clamp((y + vh * 0.8 - next) / (vh * 0.7));
      const turn = n % 2 ? 1 : -1;
      c.style.transform = `perspective(1600px) translateY(${come * 90 - gone * 14}px) rotateX(${come * 22 - gone * 5}deg) rotateZ(${come * 5 * turn}deg) scale(${1 - gone * 0.07})`;
      c.style.setProperty('--shade', gone * 0.34);
    });

    const lit = clamp((y + vh * 0.86 - at.sub) / (vh * 0.4)) * (reveal.length + 3);
    reveal.forEach((w, n) => { w.style.opacity = mix(0.18, 1, clamp((lit - n) / 3)); });

    // The card opens from a small window to the full width.
    const open = 1 - clamp((y + vh - at.card) / (vh * 0.8));
    card.style.clipPath = deck ? `inset(${open * 18}% ${open * 34}% 0 round ${mix(0, 60, open)}px)` : '';
    card.style.setProperty('--glow', 1 - open);

    steps.forEach((s, n) => s.style.setProperty('--line', clamp((y + vh * 0.85 - at.steps[n]) / (vh * 0.35))));

    const run = y + vh - at.say;
    rows.forEach((r, n) => {
      r.style.transform = `translateX(${(n ? -1700 : 0) + run * (n ? 0.55 : -0.55)}px) skewX(${clamp(speed * -0.35, -14, 14)}deg)`;
    });

    const rise = clamp((y + vh - (at.foot - giant.offsetHeight)) / giant.offsetHeight);
    glyphs.forEach((g, n) => {
      const p = 1 - clamp(rise * 1.7 - n * 0.16);
      g.style.transform = `translateY(${p * 105}%) rotate(${p * (n % 2 ? 14 : -14)}deg)`;
    });
  }

  /* The pointer. It chases the control nearest to the middle of the screen and clicks it. */

  const hand = document.createElement('img');
  hand.src = 'assets/logo.svg';
  hand.alt = '';
  hand.className = 'hand';
  const ring = document.createElement('i');
  ring.className = 'ring';
  document.body.append(ring, hand);
  const goals = [
    '.hero .get', '.feat:nth-of-type(1) .pbtn.main', '.feat:nth-of-type(2) .pbtn.main', '.feat:nth-of-type(3) .kbd.wide',
    '.feat:nth-of-type(4) .provs li:last-child', '.path.local h3', '.shot .black', '.drop .sel.mono',
    '.install li:nth-child(1) h3', '.install li:nth-child(2) h3', '.install li:nth-child(3) h3', '.install .get', '.foot a',
  ].map((s) => $(s)).filter(Boolean);
  let goal = null, x = 0, yy = 0, vx = 0, vy = 0, hit = true, ready = false;

  function point(dt) {
    if (!ready) return;
    let best = null, far = vh * 0.36;
    for (const g of goals) {
      const r = g.getBoundingClientRect();
      const d = Math.abs(r.top + r.height / 2 - vh * 0.56);
      if (d < far) { far = d; best = { g, r }; }
    }
    // a card of the deck can lie on top of the control
    if (best && deck && best.g.closest('.feat') && cards.some((c, n) => n > cards.indexOf(best.g.closest('.feat')) && c.getBoundingClientRect().top < best.r.bottom)) best = null;
    hand.classList.toggle('on', !!best);
    if (!best) { goal = null; return; }
    const tx = best.r.right - 2, ty = best.r.bottom;
    if (best.g !== goal) { goal = best.g; hit = false; }
    // critically damped spring
    const k = 90, c = 2 * Math.sqrt(k), s = Math.min(dt, 0.032);
    vx += (k * (tx - x) - c * vx) * s;
    vy += (k * (ty - yy) - c * vy) * s;
    x += vx * s;
    yy += vy * s;
    hand.style.transform = `translate(${x - 18}px, ${yy - 18}px) rotate(${clamp(vx * 0.02, -24, 24)}deg)`;
    if (!hit && Math.hypot(tx - x, ty - yy) < 7) {
      hit = true;
      ring.style.translate = `${x}px ${yy}px`;
      const ease = 'cubic-bezier(.23, 1, .32, 1)';
      ring.animate([{ opacity: 0.9, transform: 'scale(.3)' }, { opacity: 0, transform: 'scale(2.6)' }], { duration: 650, easing: ease });
      hand.animate([{ scale: 1 }, { scale: 0.8 }, { scale: 1 }], { duration: 260, easing: 'cubic-bezier(.77, 0, .175, 1)' });
      goal.animate([{ scale: 1 }, { scale: 0.94 }, { scale: 1 }], { duration: 320, easing: 'cubic-bezier(.77, 0, .175, 1)' });
      goal.classList.add('hit');
    }
  }

  /* The scan: numbered boxes on the real controls of the first screen, as the agent sees them. */

  function scan() {
    const hero = $('.hero');
    const line = make('scan', hero);
    const base = hero.getBoundingClientRect();
    const found = [...$$('h1 .word'), ...$$('.hero-t .btn'), ...$$('.tabs button')];
    const boxes = found.map((el, n) => {
      const r = el.getBoundingClientRect();
      const b = make('box', hero);
      b.setAttribute('aria-hidden', 'true');
      make('', b, n + 1);
      b.style.cssText = `left:${r.left - base.left - 5}px;top:${r.top - base.top - 3}px;width:${r.width + 10}px;height:${r.height + 6}px`;
      b.style.setProperty('--wait', `${clamp((r.top - base.top) / vh) * 900}ms`);
      return b;
    });
    setTimeout(() => {
      line.remove();
      boxes.forEach((b) => b.remove());
      const r = goals[0].getBoundingClientRect();
      [x, yy, ready] = [innerWidth * 0.9, r.top + 260, true];
    }, 2700);
  }

  /* Loop */

  const lenis = window.Lenis ? new Lenis({ lerp: 0.085, anchors: true }) : null;
  let last = -1, before = 0, soft = 0;
  function loop(now) {
    const dt = (now - before) / 1000;
    before = now;
    lenis?.raf(now);
    const y = lenis ? lenis.scroll : scrollY;
    soft = mix(soft, last < 0 ? 0 : y - last, 0.14);
    if (y !== last || Math.abs(soft) > 0.05) draw(y, soft);
    last = y;
    point(dt);
    requestAnimationFrame(loop);
  }
  new ResizeObserver(() => { measure(); last = -1; }).observe(document.body);
  addEventListener('resize', () => { measure(); last = -1; });
  document.fonts.ready.then(() => {
    measure();
    requestAnimationFrame(loop);
    if (scrollY < vh / 2) setTimeout(scan, 1650);
    else ready = true;
  });
}
if (!still) start();
