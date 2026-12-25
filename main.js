const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

// Runs steps [delay, fn] one by one. It holds while paused, off screen or in a hidden tab.
// shortcut: resume starts the delay of the current step again, change it if a step gets longer than about 3 s.
function player(el, onChange) {
  let steps = [], i = 0, timer = 0, paused = false, seen = false;
  const tick = () => {
    clearTimeout(timer);
    if (i < steps.length && !paused && seen && !document.hidden) {
      timer = setTimeout(() => { steps[i++][1](); tick(); }, steps[i][0]);
    }
    onChange({ paused, ended: i >= steps.length });
  };
  document.addEventListener('visibilitychange', tick);
  new IntersectionObserver(([e]) => { seen = e.isIntersecting; tick(); }, { threshold: 0.2 }).observe(el);
  return {
    play(list) { steps = list; i = 0; paused = false; tick(); },
    finish(list) { list.forEach(([, fn]) => fn()); steps = []; i = 0; tick(); },
    toggle() { paused = !paused; tick(); },
  };
}

function control(button, icon, label) {
  button.innerHTML = `<svg class="i" aria-hidden="true"><use href="#i-${icon}"/></svg>`;
  button.append(label);
}

/* Demo */

const frame = $('.frame');
const demoCtl = $('#demo-ctl');
const tabs = $$('[role=tab]');
let demoState = {};

const demo = player(frame, (state) => {
  demoState = state;
  demoCtl.hidden = reduced.matches;
  frame.classList.toggle('paused', state.paused);
  if (state.ended) control(demoCtl, 'play', 'Play again');
  else if (state.paused) control(demoCtl, 'play', 'Play');
  else control(demoCtl, 'pause', 'Pause');
});

function makeScene(root) {
  const stage = $('.stage', root), pill = $('.pill', root), pointer = $('.pointer', root);
  const left = $('.ph-l', pill), right = $('.ph-r', pill), label = $('.state', pill);
  const typed = $('.typed', pill), log = $('.log', pill), answer = $('.answer', pill);
  const key = (name) => $(`[data-key="${name}"]`, root);
  const texts = $$('[data-type]', root).map((el) => [el, el.textContent]);
  const command = typed.textContent;
  const result = answer.textContent;
  let view = 'rest', current = '', at = null;

  // The pill keeps its largest size. A clip-path shows the part that the view needs.
  function fit() {
    const active = $(`.v-${view}`, pill);
    const rest = view === 'rest';
    const head = 48;
    const height = rest ? head : head + active.offsetHeight + 12;
    const side = rest ? (pill.offsetWidth - 236) / 2 : 0;
    pill.style.clipPath = `inset(0px ${side}px ${pill.offsetHeight - height}px ${side}px round ${rest ? 24 : 12}px)`;
    left.style.transform = `translateX(${side}px)`;
    right.style.transform = `translateX(${-side}px)`;
  }
  function show(name, text) {
    view = name;
    label.textContent = text;
    $$('.v', pill).forEach((v) => v.classList.toggle('now', v.classList.contains(`v-${name}`)));
    fit();
  }
  // The tip lands low on the right, so the pointer does not hide the label.
  // offsetLeft ignores the tilt of the frame, getBoundingClientRect does not.
  function place() {
    if (!at) return;
    let x = at.offsetWidth * 0.8, y = at.offsetHeight * 0.75;
    for (let el = at; el && el !== stage; el = el.offsetParent) { x += el.offsetLeft; y += el.offsetTop; }
    pointer.style.transform = `translate(${x - 20}px, ${y - 20}px)`;
  }

  const on = (name, delay = 450) => [delay, () => key(name).classList.add('on')];
  const open = () => [500, () => show('input', 'Ask Glint')];
  const write = (el, text, ms = 32) => [...text].map((_, n) => [ms, () => { el.textContent = text.slice(0, n + 1); }]);
  const field = (n) => write(...texts[n], 60);
  const run = (text, delay = 500) => [delay, () => {
    if (current) {
      const li = document.createElement('li');
      li.innerHTML = '<svg class="i"><use href="#i-check"/></svg>';
      li.append(current);
      log.append(li);
      if (log.children.length > 2) log.firstChild.remove();
    }
    current = text;
    show('run', text);
  }];
  const point = (name) => [250, () => { at = key(name); place(); pointer.classList.add('on'); }];
  const click = () => [720, () => {
    if (!reduced.matches) {
      $('img', pointer).animate({ transform: ['none', 'scale(.9)', 'none'] }, { duration: 160, easing: 'cubic-bezier(.77,0,.175,1)' });
    }
  }];
  const done = (text = result, head = 'Finished') => [700, () => {
    answer.textContent = text;
    $$('.f b', root).forEach((b) => b.classList.remove('on'));
    pointer.classList.remove('on');
    show('done', head);
  }];
  const focusField = (name) => [80, () => {
    $$('.f b', root).forEach((b) => b.classList.toggle('on', b === key(`f-${name.toLowerCase()}`)));
  }];
  const fill = (name, n) => [run(`Clicking ${name}`), point(`f-${name.toLowerCase()}`), click(), focusField(name), run('Typing text', 200), ...field(n)];

  const scripts = {
    open: () => [run('Opening Notepad'), on('win'), run('Typing text', 700), ...field(0), done()],
    setting: () => [run('Opening Settings'), on('win'), run('Clicking Night light', 800), point('toggle'), click(), on('toggle', 80), done()],
    form: () => [...fill('Name', 0), ...fill('Guests', 1), ...fill('Day', 2), ...fill('Time', 3), done()],
    ask: () => [run('Clicking Send'), point('send'), [900, () => show('ask', 'Needs approval')]],
  };

  $$('[data-answer]', root).forEach((button) => button.addEventListener('click', () => {
    const steps = button.dataset.answer === 'allow'
      ? [run('Clicking Send', 0), click(), on('sent', 80), done('The message is sent.')]
      : [done('Glint did not send the message.', 'Stopped')];
    steps[0][0] = 0;
    const hadFocus = document.activeElement === button;
    reduced.matches ? demo.finish(steps) : demo.play(steps);
    if (hadFocus) root.focus({ preventScroll: true });
  }));

  function start() {
    root.classList.add('reset');
    current = '';
    at = null;
    log.replaceChildren();
    typed.textContent = '';
    answer.textContent = result;
    texts.forEach(([el]) => { el.textContent = ''; });
    $$('[data-key]', root).forEach((el) => el.classList.remove('on'));
    if (root.dataset.scene === 'form' || root.dataset.scene === 'ask') key('win').classList.add('on');
    pointer.classList.remove('on');
    pointer.style.transform = `translate(${stage.offsetWidth * 0.86}px, ${stage.offsetHeight * 0.75}px)`;
    show('rest', 'Ask Glint');
    root.offsetWidth; // applies the first state without a transition
    if (!reduced.matches) root.classList.remove('reset');
    const steps = [open(), [450, () => {}], ...write(typed, command), ...scripts[root.dataset.scene]()];
    reduced.matches ? demo.finish(steps) : demo.play(steps);
  }
  function resize() {
    if (root.hidden) return;
    root.classList.add('reset');
    fit();
    place();
    root.offsetWidth;
    if (!reduced.matches) root.classList.remove('reset');
  }
  return { root, start, resize };
}

const scenes = $$('.scene').map(makeScene);
let active = 0;

function select(n, focus) {
  active = n;
  tabs.forEach((tab, i) => {
    tab.setAttribute('aria-selected', i === n);
    tab.tabIndex = i === n ? 0 : -1;
    scenes[i].root.hidden = i !== n;
  });
  if (focus) tabs[n].focus();
  scenes[n].start();
}

tabs.forEach((tab, i) => {
  tab.addEventListener('click', () => select(i));
  tab.addEventListener('keydown', (e) => {
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    select((to + tabs.length) % tabs.length, true);
  });
});
demoCtl.addEventListener('click', () => (demoState.ended ? scenes[active].start() : demo.toggle()));
new ResizeObserver(() => scenes[active].resize()).observe(frame);

/* Try saying */

const say = $('.say');
const sayCtl = $('#say-ctl');
const lines = $$('li', say);
let line = 0;

const sayer = player(say, ({ paused }) => {
  sayCtl.hidden = reduced.matches;
  control(sayCtl, paused ? 'play' : 'pause', paused ? 'Play' : 'Pause');
});
const next = () => {
  lines[line].classList.remove('on');
  line = (line + 1) % lines.length;
  lines[line].classList.add('on');
  sayer.play([[2800, next]]);
};
sayCtl.addEventListener('click', () => sayer.toggle());

function begin() {
  select(active);
  if (reduced.matches) sayer.finish([]);
  else sayer.play([[2800, next]]);
}
reduced.addEventListener('change', begin);
// The pill is measured in the final font.
document.fonts.ready.then(begin);

/* Menu on a small screen */

const menu = $('#menu');
menu.addEventListener('click', (e) => { if (e.target.closest('a') && menu.matches(':popover-open')) menu.hidePopover(); });
