// Строка статуса (ADR-0043): чипы лимитов агентов, блок «Статусы», «Не давать уснуть» и их поповеры.
(() => {
  const St = S.st;
  const { icon } = S;
  const C = (id, title, keys, run, extra = {}) => S.cmd({ id, title, keys, run, ...extra });

  W.limits = W.limits || {
    claude: { title: 'Claude Code', logo: 'claude', account: '~/.claude', age: 2, windows: [{ name: '5 часов', used: 42, reset: '3 ч 35 мин' }, { name: 'Неделя', used: 83, reset: '2 дн 4 ч' }] },
    codex: { title: 'Codex', logo: 'codex', account: '~/.codex', age: 41, windows: [{ name: '5 часов', used: 18, reset: '4 ч 10 мин' }, { name: 'Неделя', used: 9, reset: '5 дн' }] },
  };
  W.awake = W.awake || { mode: 'auto', active: true };

  const tone = (p) => (p >= 90 ? 'e' : p >= 80 ? 'w' : '');
  const badge = { run: 'runc', wait: 'warn', err: 'errc', ok: 'okc' };

  // Вид есть в блоке, только пока есть то, что он описывает.
  S.statusItems = () => {
    const wb = S.wb(); const repo = S.repo();
    const out = [];
    const agents = S.agents();
    const waiting = agents.filter((a) => a.state === 'waiting');
    const running = agents.filter((a) => a.state === 'running');
    if (waiting.length) out.push({ kind: 'agent', st: 'wait', aria: `агенты: ${waiting.length} ждут`, rows: waiting.map((a) => ({ st: 'wait', title: a.title, sub: S.stateName(a), do: 'agent', arg: a.id, trail: 'перейти' })) });
    else if (running.length) out.push({ kind: 'agent', st: 'run', aria: `агенты: ${running.length} работают`, rows: running.map((a) => ({ st: 'run', title: a.title, sub: 'работает', do: 'agent', arg: a.id })) });
    if (wb && repo) {
      const pl = W.pipelines.filter((x) => S.project().repos.includes(x.repo)).sort((a, b) => b.id - a.id);
      const failed = pl.filter((x) => x.state === 'failed');
      const run = pl.filter((x) => x.state === 'running');
      const rows = [...failed.map((x) => ({ st: 'err', title: `#${x.id} ${x.failed || ''}`, sub: `${x.repo}: упал`, do: 'ci', arg: x.id, trail: 'лог' })), ...run.map((x) => ({ st: 'run', title: `#${x.id}`, sub: `${x.repo}: идёт`, do: 'ci', arg: x.id }))];
      if (rows.length) out.push({ kind: 'pipeline', st: failed.length ? 'err' : 'run', aria: failed.length ? 'CI: упал' : 'CI: идёт', rows });
    }
    const mrs = Object.values(W.mrs).filter((m) => m.drafts.length && S.repoWs(m.repo) === St.route.ws);
    if (mrs.length) out.push({ kind: 'review', st: 'run', aria: 'ревью: черновики', rows: mrs.map((m) => ({ icon: 'review', title: `${m.id} ${m.title}`, sub: S.fmt.plural(m.drafts.length, 'черновик', 'черновика', 'черновиков'), do: 'mr', arg: m.id })) });
    return out;
  };

  S.statusIconsHtml = () => {
    const items = S.statusItems();
    if (!items.length) return `<span class="ok-all">${icon('check', 13)}</span>`;
    return `<span class="sts">${items.map((x) => `<span class="st-i ${x.st}">${icon(x.kind, 14)}<span class="st-b">${icon(badge[x.st], 9)}</span></span>`).join('')}</span>`;
  };

  // Чип провайдера: логотип, полоса по худшему окну, проценты окон через «·». Норма нейтральная, цвет с 80 %.
  const barTone = (p) => (p >= 90 ? 'e' : p >= 80 ? 'w' : 'n');
  S.limitsHtml = () => {
    const ps = Object.entries(W.limits);
    if (!ps.length) return '';
    return ps.map(([id, p]) => {
      const worst = Math.max(...p.windows.map((w) => w.used));
      const stale = p.age > 30;
      const tip = `${p.title}: ${p.windows.map((w) => `${w.name.toLowerCase()} ${w.used}%`).join(', ')}${stale ? `, данные ${p.age} мин назад` : ''}`;
      return `<button type="button" class="${S.cx('sb num lim', stale && 'stale')}" data-cmd="status.limits" data-arg="${id}" title="${tip}  Space l" aria-label="${tip}"><span class="lim-logo">${icon(p.logo, 13)}</span><span class="lim-mini"><i class="${barTone(worst)}" style="width:${worst}%"></i></span><span>${p.windows.map((w) => `${w.used}%`).join(' · ')}</span>${stale ? `<span class="lim-stale">${icon('clock', 11)}</span>` : ''}</button>`;
    }).join('');
  };

  C('status.statuses', 'Статусы', ['Space s'], () => {
    const btn = document.querySelector('[data-cmd="status.statuses"]');
    const items = S.statusItems();
    const head = { agent: 'Агенты', pipeline: 'CI', review: 'Ревью' };
    let first = true;
    S.popover(btn, {
      title: 'Статусы', width: 340,
      body: () => (items.length ? items.map((x) => `${K.sec(head[x.kind])}${x.rows.map((r) => { const on = first; first = false; return K.row({ k: `${r.do}-${r.arg}`, st: r.st, icon: r.icon, title: r.title, sub: r.sub, trail: r.trail ? `<span class="row-k">${r.trail}</span>` : '', do: r.do, arg: r.arg, quiet: !on, on }); }).join('')}`).join('') : K.pad('Всё спокойно: агенты не ждут, CI не падал, черновиков нет.')),
      on: {
        agent: (id, o) => { S.ov.pop(o); S.openSession(id); },
        ci: (id, o) => { S.ov.pop(o); S.run('pipelines.failed'); },
        mr: (id, o) => { S.ov.pop(o); S.open('review', { key: id, target: id }); },
      },
    });
  }, { grp: 'Статусы', icon: 'info' });

  // Каждый чип открывает свой поповер. Без аргумента (клавиша, палитра) — провайдер с худшим окном.
  C('status.limits', 'Лимиты агентов', ['Space l'], (arg) => {
    const ids = Object.keys(W.limits);
    const worstOf = (id) => Math.max(...W.limits[id].windows.map((w) => w.used));
    const id = W.limits[arg] ? arg : ids.sort((a, b) => worstOf(b) - worstOf(a))[0];
    const p = W.limits[id];
    const btn = document.querySelector(`[data-cmd="status.limits"][data-arg="${id}"]`);
    S.popover(btn, {
      title: `<span class="lim-h">${icon(p.logo, 14)}${p.title}</span>`, width: 300,
      head: p.age > 30 ? `<span class="lim-w">устарело: ${p.age} мин</span>` : `<span class="meter">${p.age} мин назад</span>`,
      body: () => `<div class="pad">${p.windows.map((w) => `<div style="display:flex;justify-content:space-between"><span>${w.name}</span><span class="num ${tone(w.used) ? `lim-${tone(w.used)}` : ''}">${w.used}%</span></div><div class="lim-bar"><i class="${barTone(w.used)}" style="width:${w.used}%"></i></div><div style="color:var(--text-3);font-size:var(--t-meta);margin-bottom:8px">сброс через ${w.reset}</div>`).join('')}<div style="color:var(--text-3);font-size:var(--t-meta)">По данным агента, аккаунт ${p.account}</div></div>`,
    });
  }, { grp: 'Статусы', icon: 'gauge' });

  C('status.awake', 'Не давать уснуть', ['Space c'], () => {
    const btn = document.querySelector('[data-cmd="status.awake"]');
    const opts = [['on', 'Вкл', 'Не давать уснуть всегда'], ['auto', 'Авто', 'Пока работает или ждёт хотя бы один агент'], ['off', 'Выкл', 'Обычный сон системы']];
    S.popover(btn, {
      title: 'Не давать уснуть', width: 300,
      head: `<span class="meter">${W.awake.active ? 'удерживает' : 'не удерживает'}</span>`,
      body: () => opts.map(([id, t, s]) => `<div class="${S.cx('opt', W.awake.mode === id && 'on')}" data-do="set" data-arg="${id}">${K.radio(W.awake.mode === id)}<div><b>${t}</b><span class="s">${s}</span></div></div>`).join(''),
      on: { set: (id, o) => { W.awake.mode = id; W.awake.active = id === 'on' || (id === 'auto' && S.agents().some((a) => a.state === 'running' || a.state === 'waiting')); S.ov.pop(o); S.render(); } },
    });
  }, { grp: 'Статусы', icon: 'awake' });
})();
