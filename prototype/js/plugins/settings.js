(() => {
  const { esc } = S;
  const sections = [
    ['general', 'Общие', 'sliders'], ['appearance', 'Оформление', 'sun'], ['agents', 'Агенты', 'agent'],
    ['prompts', 'Шаблоны prompt', 'draft'], ['keys', 'Клавиши', 'keys'], ['accounts', 'Аккаунты', 'user'], ['terminal', 'Терминал', 'term'],
  ];
  // Мир сцены сверки показывает только построенные продуктом разделы и строки: остальные приходят
  // со своими шагами. Демо-мир показывает все.
  const SECTIONS_P18 = ['general', 'appearance', 'keys'];
  const ROWS_ABSENT_P18 = ['quit'];
  // Строки раздела «Клавиши» мира сцены — цели редактора продукта в порядке его таблицы целей:
  // команда прототипа, действие продукта, название продукта, если оно другое. Подпись строки без
  // группы и отбор берут действие продукта.
  const EDITOR_P19 = [
    ['palette', 'palette.open'], ['hints', 'hints.open'], ['cmdline', 'cmdline.open'], ['filter', 'panel.filter'],
    ['back', 'history.back'], ['history.forward', 'history.forward'], ['mode.toggle', 'mode.toggle'], ['mode.input', 'mode.input'],
    ['mode.navigation', 'mode.navigation'], ['terminal.new', 'panel.open.terminal', 'Открыть: Терминал'],
    ['panel.open.navigator', 'panel.open.navigator'], ['panel.open.projects', 'panel.open.projects'],
    ['panel.open.demo-list', 'panel.open.demo-list'], ['panel.open.demo-native', 'panel.open.demo-native'],
    ['settings', 'panel.open.settings', 'Открыть: Настройки'], ['wb.new', 'workbench.new'], ['wb.switch', 'workbench.switcher'],
    ['focus.h', 'panel.focus.left'], ['move.h', 'panel.move.left'], ['focus.j', 'panel.focus.down'], ['move.j', 'panel.move.down'],
    ['focus.k', 'panel.focus.up'], ['move.k', 'panel.move.up'], ['focus.l', 'panel.focus.right'], ['move.l', 'panel.move.right'],
    ['split.v', 'layout.split'], ['split.s', 'layout.split'], ['part.next', 'panel.move_part.next'], ['part.prev', 'panel.move_part.prev'],
    ['panel.close', 'panel.close'], ['panel.only', 'layout.only'], ['layout.equal', 'layout.equal'],
    ['size.w+', 'layout.wider'], ['size.w-', 'layout.narrower'], ['size.h+', 'layout.grow'], ['size.h-', 'layout.shrink'],
    ['zoom', 'layout.zoom'], ['tab.prev', 'tab.prev'], ['tab.next', 'tab.next'],
    ...['down', 'up', 'top', 'bottom', 'page_down', 'page_up', 'collapse', 'expand', 'activate'].map((id) => [`list.${id}`, `list.${id}`]),
    ['zone.left', 'layout.toggle.navigator'], ['zone.bottom', 'layout.toggle.bottom'], ['zone.right', 'layout.toggle.side'],
    ['zone.plate', 'layout.toggle.plate'], ['zone.rightOnly', 'layout.toggle.right'],
    ['theme.toggle', 'ui.appearance.cycle'], ['theme.system', 'ui.appearance.system'], ['theme.light', 'ui.appearance.light'], ['theme.dark', 'ui.appearance.dark'],
    ['app.quit', 'app.quit'], ['window.close', 'window.close'],
    ['ws.switch', 'workspace.popover'], ['projects', 'projects.manage'], ['project.add', 'project.add_form'], ['project.pick', 'project.picker'],
    ['notifications.open', 'notifications.open'],
  ];
  const shown = () => S.st.scene ? sections.filter((s) => SECTIONS_P18.includes(s[0])) : sections;
  W.settings = W.settings || {};
  W.settings.promptDraft = W.settings.promptDraft == null ? W.commitPrompt : W.settings.promptDraft;
  W.settings.terminal = W.settings.terminal || {
    path: 'ghostty.conf',
    config: 'font-family = Menlo\nfont-size = 12\nscrollback-limit = 10000000',
    font: 'Menlo', size: 12, history: 10000000,
  };
  const section = (p) => shown().find((s) => s[0] === p.state.section) || shown()[0];
  const inSection = (p, id) => section(p)[0] === id && (p.state.area === 'content' || p.state.wide);
  const match = (p, text) => S.match(text, p.filter || '') > 0;
  const sectionList = (p) => p.state.area === 'list' ? shown().filter((s) => match(p, s[1])) : shown();
  const project = (p) => { const own = W.projects[p.state.project]; return own && own.ws === S.st.route.ws ? own : S.project() || S.projectsIn(S.st.route.ws).find((x) => !x.removedAt) || null; };
  const own = (o, key) => Object.prototype.hasOwnProperty.call(o, key);
  const effective = (profile, pr) => own(profile.override || {}, pr) ? profile.override[pr] : profile.flags;
  // Пустые флаги проекта тоже переопределяют глобальный профиль при запуске.
  const launchAgent = S.launchAgent;
  if (launchAgent) S.launchAgent = (profile, ...args) => launchAgent({ ...profile, flags: effective(profile, S.project().id), override: profile.override || {} }, ...args);
  // ck — ключ сверки формы: подпись — `<ck>.label` (только строка текста над полем), поле — `<ck>.field`.
  const field = (label, options, autofocus = false, ck) => `<label class="form-l">${ck ? `<span data-ck="${ck}.label" style="display:block">${esc(label)}</span>` : esc(label)}${K.field(ck ? { ...options, ck: `${ck}.field` } : options).replace(autofocus ? '<input' : '<unused', '<input data-autofocus')}</label>`;
  const note = (text) => `<p class="row-s">${esc(text)}</p>`;
  const APPEARANCE_NOTE = 'Контраст и движение берутся из настроек системы.';
  // Ключ сверки тела `p.geo.ck`: строки обоих списков — `row.<n>` одним счётом сверху вниз через
  // колонки, переключатель строки — `<строка>.toggle` с ручкой; хвост с ключом строки отдаёт строка.
  const at = (p, part) => { const body = p.geo && p.geo.ck; return body ? `${body}.${part}` : undefined; };
  const toggle = (on) => (ck) => K.toggle(on, { ck: ck && `${ck}.toggle` });
  const radio = (on) => (ck) => K.radio(on, { ck: ck && `${ck}.radio` });
  const label = (text, ck) => `<span${ck ? ` data-ck="${ck}"` : ''}>${text}</span>`;
  const noRows = (p, title) => { const ck = at(p, 'empty'); return K.empty({ ck, title, actions: K.btn('Сбросить фильтр', { do: 'clearFilter', ck: ck && `${ck}.action.1` }) }); };
  const focusField = (p, bind) => requestAnimationFrame(() => {
    const el = document.querySelector(`[data-panel="${p.id}"] [data-bind="${bind}"]`);
    if (el) { el.focus(); if (el.select) el.select(); }
  });
  const promptError = (text) => !text.trim() ? 'Шаблон пуст. Опишите, какое сообщение коммита нужно получить.' : text.length > 16000 ? 'Шаблон длиннее 16 000 символов. Сократите его.' : /\{\{|\}\}/.test(text) ? 'Переменные в двойных скобках не поддерживаются. Замените их обычным текстом.' : '';
  // Контекст клавиши команды (решение «Контекст в прототипе»): аккорд выхода — «Ввод», клавиша с Cmd в первом
  // аккорде — «Везде», остальные — «Навигация»; общий `Ctrl-\` у `mode.toggle` — «Навигация». Клавиши строки идут
  // по слотам «Везде», «Навигация», «Ввод».
  const SLOTS = ['global', 'navigation', 'input'];
  S.keyContext = (key, id) => id === 'mode.navigation' ? 'input' : key.split(' ')[0].split('-').slice(0, -1).includes('Cmd') ? 'global' : 'navigation';
  const bySlot = (keys, id) => SLOTS.flatMap((slot) => keys.filter((k) => S.keyContext(k, id) === slot));
  // Клавиши строки: действующие в мире, у строки аккорда выхода — сам аккорд.
  const editorKeys = (c) => bySlot(c.id === 'mode.navigation' ? [S.modeKey()] : S.liveKeysOf(c), c.id);
  const editorRows = () => S.st.scene
    ? EDITOR_P19.map(([id, action, title]) => { const c = S.command(id); return { c, action, title: title || c.title }; })
    : S.commands.filter((c) => c.title).map((c) => ({ c, action: c.id, title: c.title }));
  const commandList = (p) => editorRows().map((r) => ({ ...r, keys: editorKeys(r.c) })).filter((r) => {
    const text = `${r.title} ${r.action} ${r.c.grp || ''} ${r.keys.join(' ')}`;
    return match(p, text) && S.match(text, p.state.keyFilter || '') > 0;
  });

  function navigate(p, id) {
    if (!shown().some((s) => s[0] === id)) return;
    const old = { area: p.state.area, section: p.state.section, row: p.state.row, cur: p.state.cur, filter: p.filter };
    S.mark(p, () => { Object.assign(p.state, { area: old.area, section: old.section, row: old.row, cur: old.cur }); p.filter = old.filter; });
    p.state.section = id; p.state.cur = shown().findIndex((s) => s[0] === id); p.state.row = 0; p.state.area = 'content'; p.filter = '';
    S.render();
  }
  function rows(p) {
    const pr = project(p);
    let out = [];
    switch (section(p)[0]) {
      case 'general':
        out = [
          ...(S.wb() ? [{ id: 'workbench', title: 'Рабочая область', sub: `${S.project().title} / ${S.wb().title}`, icon: 'grid', do: 'switchWorkbench' }] : []),
          ...[['left', 'Левая зона'], ['right', 'Правая зона'], ['bottom', 'Нижняя зона']].map(([zone, title]) => ({ id: `zone-${zone}`, title, sub: S.layout().hidden[zone] ? 'Скрыта' : 'Показана', trail: toggle(!S.layout().hidden[zone]), do: 'toggleZone', arg: zone })),
          { id: 'quit', title: 'Спрашивать при выходе', sub: 'Сессии всегда продолжают работу после выхода', trail: toggle(!S.st.prefs.quitSilent), do: 'toggleQuit' },
          { id: 'cross', title: 'Показывать внимание других воркспейсов', sub: 'Число у переключателя: агент ждёт ответа или упал запуск. Названия только в его списке', trail: toggle(S.st.prefs.crossAttention), do: 'toggleCross' },
          { id: 'keys', title: 'Клавиши навигации', sub: 'Настроить команды и последовательности', icon: 'keys', do: 'section', arg: 'keys' },
        ].filter((r) => !S.st.scene || !ROWS_ABSENT_P18.includes(r.id)); break;
      case 'appearance':
        // Контраст и движение берутся из настроек системы: своих переключателей у раздела нет.
        out = [['system', 'Системная тема', 'appearanceSystem'], ['light', 'Светлая тема', 'sun'], ['dark', 'Тёмная тема', 'moon']]
          .map(([theme, title, icon]) => ({ id: theme, title, icon, trail: radio(S.appearance() === theme), do: 'theme', arg: theme })); break;
      case 'agents':
        out = [...(pr ? [{ id: 'project', title: 'Проект для переопределения', sub: pr.title, icon: 'folder', do: 'nextProject' }] : []), ...W.profiles.map((profile) => ({ id: profile.id, title: profile.title, sub: `${profile.command} ${effective(profile, pr ? pr.id : '') || ''}`.trim(), trail: profile.default ? K.chip('По умолчанию') : '', icon: 'agent', do: 'editProfile', arg: profile.id }))]; break;
      case 'prompts':
        out = [
          { id: 'edit', title: 'Сообщение коммита', sub: 'Редактировать шаблон', icon: 'draft', do: 'editPrompt' },
          { id: 'check', title: 'Проверить шаблон', icon: 'check', do: 'validatePrompt' },
          { id: 'save', title: 'Сохранить шаблон', sub: W.settings.promptDraft === W.commitPrompt ? 'Изменений нет' : 'Есть несохранённые изменения', do: 'savePrompt' },
          { id: 'revert', title: 'Вернуть сохранённый текст', icon: 'undo', do: 'revertPrompt' },
        ]; break;
      case 'keys':
        // Плашки — `<строка>.key` или `<строка>.key.<n>` подряд через все слоты, часть справа с плашками без
        // ключа; «Не назначено» — текст `<строка>.trail`.
        out = commandList(p).map(({ c, action, title, keys }) => ({ id: c.id, title, sub: c.grp || action, icon: c.icon || 'keys', trail: keys.length ? (ck) => K.kbd(keys.join(' '), ck && `${ck}.key`) : 'Не назначено', do: 'recordKey', arg: c.id })); break;
      case 'accounts':
        out = W.accounts.filter((a) => a.ws === S.st.route.ws).map((a) => ({ id: a.id, title: a.host, sub: `${a.user || 'Не подключён'}, ${a.note || ''}`, icon: a.provider, trail: K.status(a.state === 'ok' ? 'ok' : 'err', a.state === 'ok' ? 'Подключён' : 'Токен истёк'), do: 'editAccount', arg: a.id })); break;
      case 'terminal':
        out = [
          { id: 'config', title: 'ghostty.conf', sub: 'Конфигурация только для чтения', icon: 'file', do: 'readConfig' },
          ...Object.values(W.sessions).filter((s) => s.kind === 'term' && S.wsOf(s.wb) === S.st.route.ws).map((s) => ({ id: s.id, title: s.title, sub: 'Открыть историю сессии', icon: 'term', do: 'terminalHistory', arg: s.id })),
        ]; break;
    }
    return section(p)[0] === 'keys' ? out : out.filter((r) => match(p, `${r.title} ${r.sub || ''}`));
  }
  const currentRow = (p) => { const list = rows(p); return list[S.clamp(p.state.row, 0, Math.max(0, list.length - 1))]; };
  function activate(p, id) {
    const list = rows(p); const i = id == null ? S.clamp(p.state.row, 0, Math.max(0, list.length - 1)) : list.findIndex((r) => r.id === id);
    const r = list[i]; if (!r) return;
    p.state.row = i; p.state.area = 'content';
    S.plugins.settings.actions[r.do].run(p, r.arg);
  }
  function move(p, delta) {
    if (p.state.area === 'list') {
      const list = sectionList(p); const index = list.findIndex((s) => s[0] === p.state.section);
      const next = list[S.clamp(index + delta, 0, Math.max(0, list.length - 1))];
      if (next) { p.state.section = next[0]; p.state.cur = shown().findIndex((s) => s[0] === next[0]); p.state.row = 0; }
    } else p.state.row = S.clamp(p.state.row + delta, 0, Math.max(0, rows(p).length - 1));
    S.render();
  }

  function editProfile(p, id) {
    const profile = W.profiles.find((x) => x.id === id); if (!profile) return;
    const pr = project(p);
    const error = (st) => !st.command.trim() ? 'Укажите команду запуска.' : /[\r\n\0]/.test(st.command + st.flags + st.projectFlags) ? 'Команда и флаги должны занимать одну строку.' : '';
    S.sheet({
      title: `Профиль ${esc(profile.title)}`, icon: 'agent', width: 520, sub: `Настройки проекта ${esc(pr.title)} имеют приоритет над глобальными. Уже запущенные сессии сохраняют свои параметры.`,
      state: { command: profile.command, flags: profile.flags || '', override: own(profile.override || {}, pr.id), projectFlags: effective(profile, pr.id) || '', isDefault: !!profile.default, error: '' },
      body: (o) => `${field('Команда', { bind: 'command', value: o.state.command, mono: true }, true)}${field('Глобальные флаги', { bind: 'flags', value: o.state.flags, mono: true, placeholder: '--model opus' })}
        ${K.row({ title: `Переопределить для ${esc(pr.title)}`, lead: K.check(o.state.override), do: 'override', trail: K.kbd('Alt-o') })}
        ${o.state.override ? field('Флаги проекта', { bind: 'projectFlags', value: o.state.projectFlags, mono: true, placeholder: 'Пустое значение отключает глобальные флаги' }) : ''}
        ${K.row({ title: 'Профиль по умолчанию', lead: K.radio(o.state.isDefault), do: 'default', trail: K.kbd('Alt-d') })}
        ${K.sec('Команда при следующем запуске')}${K.pad(`<div class="mono">${esc(`${o.state.command} ${o.state.override ? o.state.projectFlags : o.state.flags}`.trim())}</div>`)}
        ${o.state.error ? K.banner('err', 'Профиль не сохранён', esc(o.state.error)) : ''}`,
      on: { override: (_, o) => { o.state.override = !o.state.override; }, default: (_, o) => { o.state.isDefault = !o.state.isDefault; } },
      onBind: () => S.render(),
      actions: [
        { label: 'Отменить', key: 'Esc' },
        { label: 'Приоритет проекта', key: 'Alt-o', close: false, run: (o) => { o.state.override = !o.state.override; S.render(); } },
        { label: 'По умолчанию', key: 'Alt-d', close: false, run: (o) => { o.state.isDefault = !o.state.isDefault; S.render(); } },
        { label: 'Сохранить', kind: 'primary', key: 'Enter', close: false, run: (o) => {
          o.state.error = error(o.state); if (o.state.error) { S.render(); return; }
          profile.command = o.state.command.trim(); profile.flags = o.state.flags.trim(); profile.override = profile.override || {};
          if (o.state.override) profile.override[pr.id] = o.state.projectFlags.trim(); else delete profile.override[pr.id];
          if (o.state.isDefault) W.profiles.forEach((x) => { x.default = x === profile; });
          else if (profile.default && W.profiles.length > 1) { profile.default = false; W.profiles.find((x) => x !== profile).default = true; }
          S.ov.pop(o); p.state.notice = 'Профиль сохранён. При запуске используются флаги проекта, если задано переопределение.'; S.render();
        } },
      ],
    });
  }

  function editAccount(p, id) {
    const account = W.accounts.find((x) => x.id === id); if (!account) return;
    S.sheet({
      title: account.state === 'ok' ? `Токен ${esc(account.host)}` : `Обновить токен ${esc(account.host)}`, icon: account.provider, width: 460,
      sub: account.state === 'ok' ? 'Новый токен заменит сохранённый в прототипе.' : 'Срок токена истёк. Введите новый токен, чтобы восстановить доступ.',
      state: { token: '', error: '' },
      body: (o) => `${K.kv([['Сервер', esc(account.host)], ['Пользователь', esc(account.user || 'Не указан')], ['Состояние', esc(account.note || '')]])}${field('Новый токен', { bind: 'token', value: o.state.token, placeholder: 'Вставьте токен' }, true).replace('<input ', '<input type="password" autocomplete="off" ')}${o.state.error ? K.banner('err', 'Токен не сохранён', esc(o.state.error)) : ''}`,
      onBind: () => S.render(),
      actions: [{ label: 'Отменить', key: 'Esc' }, { label: 'Сохранить токен', kind: 'primary', key: 'Enter', close: false, run: (o) => {
        const token = o.state.token.trim();
        if (token.length < 8 || /\s/.test(token)) { o.state.error = 'Нужен токен длиной от 8 символов без пробелов. Проверьте значение.'; S.render(); return; }
        account.token = token; account.state = 'ok'; account.note = 'Токен обновлён в прототипе';
        o.state.token = ''; S.ov.pop(o); p.state.notice = `Токен ${account.host} обновлён.`; S.render();
      } }],
    });
  }

  // Проверки записи в общем порядке продукта и CLI (решения «Отказы записи», «Конфликт», «Контекст в прототипе»):
  // пустая запись, длина, зарезервированное, аккорд выхода, клавиша панели, привязка вне редактора, конфликт.
  // Считаются по действующим привязкам мира с выведенным контекстом.
  const MAX_CHORDS = 4;
  const SYSTEM_CHORDS = ['Cmd-Space', 'Ctrl-Space', 'Cmd-Tab'];
  const CONTEXT_TITLE = { global: 'Везде', navigation: 'Навигация', input: 'Ввод' };
  const RECORD_NOTE = 'Enter сохраняет запись, Backspace удаляет последнюю клавишу. Ctrl-Enter добавляет Enter в последовательность.';
  const overlaps = (a, b) => a === b || a.startsWith(`${b} `) || b.startsWith(`${a} `);
  // Между «Вводом» и «Навигацией» конфликта нет: в одной цепочке поиска они не стоят.
  const inChain = (a, b) => a === 'global' || b === 'global' || a === b;
  const liveBindings = () => [
    ...S.commands.filter((c) => c.id !== 'mode.navigation').flatMap((c) => S.liveKeysOf(c).map((key) => ({ c, key, ctx: S.keyContext(key, c.id) }))),
    { c: S.command('mode.navigation'), key: S.modeKey(), ctx: 'input' },
  ];
  const panelKeys = () => Object.values(S.plugins).flatMap((def) => Object.values(def.actions || {}).flatMap((a) => (a.key ? [].concat(a.key) : [])));
  const titleOf = (c) => (editorRows().find((r) => r.c === c) || {}).title || c.title || c.id;
  function checkRecord(c, tokens) {
    if (!tokens.length) return { error: 'Нажмите сочетание или последовательность клавиш.' };
    if (tokens.length > MAX_CHORDS) return { error: 'Последовательность длиннее четырёх клавиш. Сократите её.' };
    const reserved = 'Сочетание занято системой или переключением режима. Запишите другое.';
    if (tokens.some((t) => SYSTEM_CHORDS.includes(t))) return { error: reserved };
    const seq = tokens.join(' ');
    const ctx = S.keyContext(seq, c.id);
    const live = liveBindings();
    if (c.id === 'mode.navigation') {
      const mods = tokens[0].split('-').slice(0, -1);
      if (tokens.length !== 1 || !(mods.includes('Cmd') || mods.includes('Ctrl'))) return { error: 'Аккорд выхода — одно сочетание с Cmd или Ctrl.' };
    } else if (ctx !== 'navigation' && live.some((b) => b.c.id === 'mode.navigation' && overlaps(b.key, seq))) return { error: reserved };
    // Возврат к умолчанию своего контекста проходит всегда.
    const defaults = (c.keys || []).filter((k) => S.keyContext(k, c.id) === ctx);
    if (ctx !== 'input' && !defaults.includes(seq) && panelKeys().some((k) => overlaps(k, seq))) return { error: 'Первую клавишу используют панели или режим ввода. Начните с сочетания с модификатором или Space.' };
    // Своя привязка мешает, только если она в соседнем контексте цепочки и не равна записи.
    const collisions = live.filter((b) => inChain(ctx, b.ctx) && overlaps(b.key, seq)).map((b) => ({ ...b, own: b.c.id === c.id })).filter((b) => !(b.own && (b.ctx === ctx || b.key === seq)));
    const foreign = collisions.find((b) => !b.own && !editorRows().some((r) => r.c === b.c));
    if (foreign) return { error: `Сочетание занято привязкой, которую редактор не меняет: ${foreign.c.id}. Измените её в keymap.toml.` };
    collisions.sort((a, b) => SLOTS.indexOf(a.ctx) - SLOTS.indexOf(b.ctx) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
    return { seq, ctx, collisions };
  }
  // Строка sheet конфликта — команда в одном контексте, её снимаемые клавиши через запятую.
  const conflictRows = (collisions) => collisions.reduce((out, b) => {
    const row = out.find((r) => r.c === b.c && r.ctx === b.ctx);
    if (row) row.keys.push(b.key); else out.push({ c: b.c, ctx: b.ctx, keys: [b.key] });
    return out;
  }, []);
  // Запись заменяет клавиши команды своего контекста и сохраняет клавиши других слотов.
  function applyKey(p, row, rec, replace) {
    if (replace) rec.collisions.forEach((b) => { S.st.keymap[b.c.id] = S.keysOf(b.c).filter((k) => k !== b.key); });
    if (row.c.id === 'mode.navigation') S.st.keymap.escape = rec.seq;
    else S.st.keymap[row.c.id] = [...S.keysOf(row.c).filter((k) => S.keyContext(k, row.c.id) !== rec.ctx), rec.seq];
    S.clearPending();
    p.state.notice = `Команда «${row.title}»: ${rec.seq}. Привязка уже действует.`; S.render();
  }
  // Ключи тела sheet записи: место записи `<content>.record` с подсказкой `.hint` или плашками `.key[.<n>]`,
  // пояснение `.record.note`, кнопки `.record.action.<n>`, баннер ошибки `<content>.banner`.
  function recordKey(p, id) {
    const row = editorRows().find((r) => r.c.id === id); if (!row) return;
    let o; let capture;
    const clearCapture = () => { if (S.kb === capture) S.kb = null; };
    const save = () => {
      const rec = checkRecord(row.c, o.state.tokens);
      o.state.error = rec.error || '';
      if (o.state.error) { S.render(); return; }
      clearCapture(); S.ov.pop(o);
      if (!rec.collisions.length) { applyKey(p, row, rec, false); return; }
      // Ключи тела: разделы `<content>.section.<n>`, текст `.pad.<n>`, строки `.row.<n>` — у каждого свой счёт.
      S.sheet({
        ck: 'sheet', title: 'Конфликт клавиш', icon: 'keys', width: 480,
        sub: `Последовательность ${esc(rec.seq)} пересекается с существующими привязками.`,
        body: (_, ck) => {
          const at = (part, n) => ck && `${ck}.${part}.${n}`;
          return `${K.sec('Изменяемая команда', '', at('section', 1))}${K.pad(esc(row.title), at('pad', 1))}${K.sec('Будут сняты пересекающиеся привязки', '', at('section', 2))}${conflictRows(rec.collisions).map((x, i) => K.row({ title: esc(titleOf(x.c)), sub: x.keys.map(esc).join(', '), trail: CONTEXT_TITLE[x.ctx], ck: at('row', i + 1) })).join('')}`;
        },
        actions: [
          { label: 'Отменить', key: 'Esc' },
          { label: 'Записать другое', key: 'r', run: () => recordKey(p, row.c.id) },
          { label: 'Заменить', kind: 'primary', key: 'Enter', run: () => applyKey(p, row, rec, true) },
        ],
      });
    };
    o = S.sheet({
      ck: 'sheet', title: 'Записать сочетание', icon: 'keys', width: 480, sub: esc(row.title), state: { tokens: [], error: '' },
      body: (x, ck) => {
        const at = (part) => ck && `${ck}.${part}`;
        const mark = (key) => (key ? ` data-ck="${key}"` : '');
        const rec = at('record');
        const place = x.state.tokens.length ? K.kbd(x.state.tokens.join(' '), rec && `${rec}.key`) : `<span${mark(at('record.hint'))} style="display:block">Нажмите клавиши по порядку.</span>`;
        return `<div class="pad"${mark(rec)}>${place}</div><p class="row-s"${mark(at('record.note'))}>${esc(RECORD_NOTE)}</p>${x.state.error ? K.banner('err', 'Сочетание не записано', esc(x.state.error), '', at('banner')) : ''}${K.btn('Добавить Enter', { do: 'enter', small: true, key: 'Ctrl-Enter', ck: at('record.action.1'), keyCk: true })} ${K.btn('Очистить запись', { do: 'clear', small: true, ck: at('record.action.2') })}`;
      },
      on: { enter: () => { o.state.tokens.push('Enter'); o.state.error = ''; }, clear: () => { o.state.tokens = []; o.state.error = ''; } },
      actions: [{ label: 'Отменить', key: 'Esc' }, { label: 'Сохранить', kind: 'primary', key: 'Enter', close: false, run: save }],
    });
    capture = { owner: p.id, capture(tok, e) {
      if (!S.st.overlays.includes(o)) { clearCapture(); return; }
      if (e && (e.isComposing || e.repeat)) return;
      if (tok === 'Esc') { S.ov.pop(o); return; }
      if (tok === 'Enter') { save(); return; }
      if (tok === 'Ctrl-Enter') { o.state.tokens.push('Enter'); o.state.error = ''; S.render(); return; }
      if (tok === 'Backspace') o.state.tokens.pop(); else o.state.tokens.push(tok);
      o.state.error = ''; S.render();
    } };
    S.kb = capture; o.onClose = clearCapture;
  }

  function terminalHistory(p, id) {
    const session = W.sessions[id]; if (!session) return;
    const panel = Object.values(S.st.panels).find((x) => x.plugin === 'terminal' && x.state.sid === id);
    const hist = panel ? panel.state.hist || [] : [];
    S.sheet({
      title: `История ${esc(session.title)}`, icon: 'term', width: 520,
      body: () => hist.length ? K.code(hist) : K.empty({ title: 'История команд пуста', text: 'Откройте терминал и выполните команду.' }),
      actions: [{ label: 'Закрыть', key: 'Esc' }, { label: 'Открыть терминал', kind: 'primary', key: 'Enter', run: () => S.openSession(id) }],
    });
  }
  function readConfig() {
    const terminal = W.settings.terminal;
    S.sheet({ title: 'ghostty.conf', icon: 'file', width: 520, sub: `${terminal.path}. Только чтение.`, body: () => K.field({ bind: 'config', value: terminal.config, rows: 10, mono: true, ro: true }), actions: [{ label: 'Закрыть', kind: 'primary', key: 'Enter' }] });
  }

  // Пустая выдача обоих списков несёт ключ `empty` только в области курсора.
  function sidebar(p, keyEmpty = true) {
    const list = sectionList(p);
    return `${K.ctx(label('Разделы', at(p, 'toolbar.title')), '', at(p, 'toolbar'))}${K.scroll(list.map(([id, title, icon], i) => K.row({ k: id, ck: at(p, `row.${i + 1}`), title, icon, on: p.state.section === id, quiet: p.state.area !== 'list' || S.focused() !== p, do: 'section', arg: id })).join('') || (keyEmpty ? noRows(p, 'Раздел не найден') : K.empty({ title: 'Раздел не найден', actions: K.btn('Сбросить фильтр', { do: 'clearFilter' }) })))}`;
  }
  function content(p, geo, first = 0, keyEmpty = true) {
    const [id, title] = section(p);
    const list = rows(p);
    p.state.row = S.clamp(p.state.row, 0, Math.max(0, list.length - 1));
    const rowHtml = list.map((r, i) => { const ck = at(p, `row.${first + i + 1}`); return K.row({ k: r.id, ck, title: esc(r.title), sub: r.sub ? esc(r.sub) : '', icon: r.icon, trail: typeof r.trail === 'function' ? r.trail(ck) : r.trail, trailCk: typeof r.trail !== 'function', on: i === p.state.row && p.state.area === 'content', quiet: S.focused() !== p, do: 'activate', arg: r.id, tall: geo.size !== 'ShortBar' }); }).join('');
    let before = ''; let after = '';
    // Пояснение и предпросмотр стоят под строками раздела и уходят вместе с ними при пустой выдаче
    // фильтра; строка предпросмотра продолжает счёт строк тела.
    if (id === 'appearance' && list.length) {
      const chip = (n, text, tone) => K.chip(text, { tone, ck: at(p, `chip.${n}`) });
      after = `<div class="pad" style="display:flex;white-space:nowrap">${label(APPEARANCE_NOTE, at(p, 'note.1')).replace('<span', '<span class="row-s"')}</div>${K.sec('Предпросмотр темы', '', at(p, 'section.1'))}${K.pad(`${chip(1, 'Выбрано', 'info')} ${chip(2, 'В работе', 'wait')} ${chip(3, 'Готово', 'ok')}`)}${K.row({ ck: at(p, `row.${first + list.length + 1}`), title: 'Строка в фокусе', sub: 'Тема применяется сразу ко всему приложению', on: true, quiet: true })}`;
    }
    if (id === 'agents') before = K.pad('Флаги проекта заменяют глобальные целиком. Пустое переопределение запускает агента без глобальных флагов.');
    if (id === 'prompts') {
      before = K.pad(`${field('Шаблон сообщения коммита', { bind: 'prompt', value: W.settings.promptDraft, rows: geo.size === 'ShortBar' ? 4 : 10 })}${note('Diff из index передаётся вместе с шаблоном. После проверки сохраните изменения.')}`);
      if (W.settings.promptResult) after = K.banner(W.settings.promptResult.error ? 'err' : 'ok', W.settings.promptResult.error ? 'Проверьте шаблон' : 'Шаблон проверен', esc(W.settings.promptResult.text));
    }
    if (id === 'keys') before = K.pad(field('Найти команду', { bind: 'keyFilter', value: p.state.keyFilter || '', placeholder: 'Название, команда или клавиши' }, false, at(p, 'form')));
    if (id === 'accounts') before = W.accounts.filter((a) => a.ws === S.st.route.ws && a.state !== 'ok').map((a) => K.banner('err', `Токен ${esc(a.host)} истёк`, 'Обновите токен, чтобы восстановить доступ.', K.btn('Обновить', { do: 'editAccount', arg: a.id, small: true }))).join('');
    if (id === 'terminal') {
      const t = W.settings.terminal;
      before = K.pad(`${K.kv([['Шрифт', esc(t.font)], ['Размер', `${t.size} пт`], ['История вывода', `${S.fmt.num(t.history / 1000000)} МБ`]])}${note('Параметры терминала читаются из ghostty.conf. Конфигурация в этой панели доступна только для чтения.')}`);
      after = K.pad(K.field({ bind: 'terminalConfig', value: t.config, rows: 4, mono: true, ro: true }));
    }
    return `${K.ctx(label(title, at(p, 'detail.title')), geo.size === 'Narrow' ? K.btn('К разделам', { do: 'back', small: true, kind: 'flat', ck: at(p, 'detail.back') }) : '', at(p, 'detail.toolbar'))}${K.scroll(`${p.state.notice ? K.banner('ok', 'Сохранено', esc(p.state.notice), K.btn('Закрыть', { do: 'dismiss', small: true, ck: at(p, 'banner.action.1') }), at(p, 'banner')) : ''}${before}${rowHtml || (keyEmpty ? noRows(p, 'Ничего не найдено') : K.empty({ title: 'Ничего не найдено', actions: K.btn('Сбросить фильтр', { do: 'clearFilter' }) }))}${after}`, 'set-list')}`;
  }
  function savePrompt(p, checkOnly) {
    const error = promptError(W.settings.promptDraft);
    W.settings.promptResult = { error: !!error, text: error || 'Шаблон заполнен, не содержит неподдерживаемых переменных и готов к использованию.' };
    if (!error && !checkOnly) { W.commitPrompt = W.settings.promptDraft; p.state.notice = 'Шаблон сообщения коммита сохранён.'; }
    S.render();
  }

  S.plugin({
    id: 'settings', title: 'Настройки', icon: 'gear', cardinality: 'app', defaultZone: 'center', placements: ['left', 'right', 'center', 'bottom'], minSize: { w: 300, h: 200 }, inputDefault: false,
    init(p, opts = {}) { Object.assign(p.state, { area: 'list', section: shown().some((s) => s[0] === opts.section) ? opts.section : 'general', cur: 0, row: 0, project: W.workbenches[p.wb] ? W.workbenches[p.wb].project : null, keyFilter: '', notice: '' }); if (opts.section) p.state.area = 'content'; },
    reopen(p, opts = {}) { if (opts.moved && W.workbenches[p.wb]) p.state.project = W.workbenches[p.wb].project; if (opts.section) navigate(p, opts.section); },
    meter: () => ({ kind: 'estimate', text: '≈ 0% CPU · 1,8 МБ' }),
    context: (p) => [{ label: `Настройки: ${section(p)[1]}`, icon: 'gear' }],
    view(p, geo) {
      p.state.wide = ['center', 'bottom'].includes(geo.zone) && geo.size !== 'Narrow' && geo.width >= 620;
      const narrow = () => p.state.area === 'list' ? sidebar(p) : content(p, geo);
      const wide = () => {
        if (geo.size === 'Narrow' || geo.width < 620) return narrow();
        const both = !sectionList(p).length && !rows(p).length;
        return K.cols([{ w: geo.size === 'Wide' ? '210px' : '180px', html: sidebar(p, !both || p.state.area === 'list') }, { html: content(p, geo, sectionList(p).length, !both || p.state.area === 'content') }], '', p.geo && p.geo.ck);
      };
      return K.adapt(geo, { left: narrow, right: narrow, center: wide, bottom: wide });
    },
    onBind(p, name, value) {
      if (name === 'prompt') { W.settings.promptDraft = value; W.settings.promptResult = null; p.state.notice = ''; }
      if (name === 'keyFilter') { p.state.keyFilter = value; p.state.row = 0; }
      S.render();
    },
    destroy(p) { if (S.kb && S.kb.owner === p.id) S.kb = null; },
    actions: {
      down: { title: 'Вниз', key: ['j', 'Down'], menu: false, run: (p) => move(p, 1) },
      up: { title: 'Вверх', key: ['k', 'Up'], menu: false, run: (p) => move(p, -1) },
      open: { title: 'Открыть или изменить', key: ['Enter', 'l'], hint: 'Открыть', run: (p) => { if (p.state.area === 'list') { const s = sectionList(p).find((x) => x[0] === p.state.section) || sectionList(p)[0]; if (s) navigate(p, s[0]); } else activate(p); } },
      back: { title: 'К разделам', key: 'h', hint: 'Назад', when: (p) => p.state.area === 'content', run: (p) => { p.state.area = 'list'; p.filter = ''; S.render(); } },
      section: { title: '', menu: false, run: navigate },
      toggleCross: { title: '', menu: false, run: () => { S.st.prefs.crossAttention = !S.st.prefs.crossAttention; S.render(); } },
      toggleQuit: { title: '', menu: false, run: () => { S.st.prefs.quitSilent = !S.st.prefs.quitSilent; S.render(); } },
      activate: { title: '', menu: false, run: activate },
      switchWorkbench: { title: 'Переключить рабочую область', when: (p) => inSection(p, 'general'), run: () => S.switcher() },
      toggleZone: { title: '', menu: false, run: (p, zone) => S.toggleZone(zone) },
      theme: { title: '', menu: false, run: (p, theme) => S.setAppearance(theme) },
      nextProject: { title: 'Следующий проект для переопределения', when: (p) => inSection(p, 'agents'), run: (p) => { const ids = S.projectsIn(S.st.route.ws).filter((x) => !x.removedAt).map((x) => x.id); p.state.project = ids[(ids.indexOf(project(p).id) + 1) % ids.length]; S.render(); } },
      editProfile: { title: 'Изменить профиль агента', when: (p) => inSection(p, 'agents') && currentRow(p) && currentRow(p).id !== 'project', run: (p, id) => editProfile(p, id || (currentRow(p) || {}).id) },
      editPrompt: { title: 'Редактировать шаблон', key: 'e', when: (p) => inSection(p, 'prompts'), hint: 'Изменить', run: (p) => { p.state.area = 'content'; S.render(); focusField(p, 'prompt'); } },
      validatePrompt: { title: 'Проверить шаблон', key: 'v', when: (p) => inSection(p, 'prompts'), run: (p) => savePrompt(p, true) },
      savePrompt: { title: 'Сохранить шаблон', key: 'Cmd-Enter', when: (p) => inSection(p, 'prompts'), run: (p) => savePrompt(p, false) },
      revertPrompt: { title: 'Вернуть сохранённый шаблон', when: (p) => inSection(p, 'prompts'), run: (p) => { W.settings.promptDraft = W.commitPrompt; W.settings.promptResult = null; S.render(); } },
      recordKey: { title: 'Записать сочетание', key: 'r', hint: 'Записать', when: (p) => inSection(p, 'keys') && !!currentRow(p), run: (p, id) => recordKey(p, id || currentRow(p).id) },
      removeKey: { title: 'Убрать привязку команды', key: 'x', when: (p) => inSection(p, 'keys') && !!currentRow(p), run: (p) => { const row = currentRow(p); if (!row) return; if (row.id === 'mode.navigation') { S.refuse('Аккорд выхода нельзя оставить без клавиши.'); return; } S.st.keymap[row.id] = []; p.state.notice = `Привязка команды «${row.title}» снята.`; S.clearPending(); S.render(); } },
      editAccount: { title: 'Обновить токен', key: 'e', when: (p) => inSection(p, 'accounts') && !!currentRow(p), run: (p, id) => editAccount(p, id || currentRow(p).id) },
      readConfig: { title: 'Открыть ghostty.conf', when: (p) => inSection(p, 'terminal'), run: readConfig },
      terminalHistory: { title: '', menu: false, run: terminalHistory },
      dismiss: { title: '', menu: false, run: (p) => { p.state.notice = ''; S.render(); } },
      clearFilter: { title: 'Сбросить фильтр', when: (p) => !!p.filter || !!p.state.keyFilter, run: (p) => { p.filter = ''; p.state.keyFilter = ''; p.state.row = 0; S.render(); } },
    },
  });
})();
