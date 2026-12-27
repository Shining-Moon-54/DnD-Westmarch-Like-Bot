// Shows the pages of the bot in the browser. The server sends text, buttons,
// menus and forms in the format of Discord; this file only draws them.
//
// NOTE: Texts are written by users. They are only ever added as text nodes,
// never as HTML, so that nobody can place a script on a page.
'use strict';

/** Kinds of components, as numbered by Discord. */
const BUTTON = 2, CHOICES = 3, TEXT_INPUT = 4, PEOPLE = 5, ROLES = 6,
  CHANNELS = 8, PLAIN_TEXT = 10, LABEL = 18, FILE = 19;
const BUTTON_STYLES = { 1: 'primary', 3: 'success', 4: 'danger' };
const FORUM = 15;

const byId = (id) => document.getElementById(id);
let german = true;
const t = (de, en) => (german ? de : en);

/** Create an element: properties, then children (elements or text). */
function make(tag, properties = {}, ...children) {
  const element = Object.assign(document.createElement(tag), properties);
  element.append(...children);
  return element;
}

// ---- Talking to the server ------------------------------------------------

class Failure extends Error {
  constructor(status, text) { super(text); this.status = status; }
}

async function request(path, body) {
  const options = body === undefined ? {} : { method: 'POST', body };
  if (typeof body === 'string') options.headers = { 'Content-Type': 'application/json' };
  let response, answer;
  try {
    response = await fetch(`/api/v1/${path}`, options);
    answer = await response.json();
  } catch {
    if (response?.status === 413) throw new Failure(413, t('Die Datei ist zu groß.', 'The file is too large.'));
    throw new Failure(0, t('Der Bot ist nicht erreichbar.', 'The bot is not reachable.'));
  }
  if (!response.ok) throw new Failure(response.status, answer.error);
  return answer;
}

/** Keep each answer, because names and roles rarely change. */
const remembered = new Map();
function remember(path) {
  if (!remembered.has(path)) {
    const answer = request(path);
    answer.catch(() => remembered.delete(path));
    remembered.set(path, answer);
  }
  return remembered.get(path);
}

// ---- Texts ----------------------------------------------------------------

const INLINE = new RegExp([
  /```(?:\w*\n)?([\s\S]+?)```/, /`([^`]+)`/, /\*\*([\s\S]+?)\*\*/, /__([\s\S]+?)__/,
  /~~([\s\S]+?)~~/, /\|\|([\s\S]+?)\|\|/, /\*([^*\n]+)\*/,
  /\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/, /<(@&|@!?|#)(\d+)>/, /<t:(-?\d+)(?::(\w))?>/,
  /(https?:\/\/[^\s<>]+)/,
].map((part) => part.source).join('|'), 'g');

/** Formatting inside a line: bold, links, names, dates … */
function inline(text) {
  const parts = [];
  let end = 0;
  for (const found of text.matchAll(INLINE)) {
    parts.push(text.slice(end, found.index));
    end = found.index + found[0].length;
    const [, block, code, bold, underlined, struck, spoiler, italic, label, address,
      kind, id, seconds, format, link] = found;
    if (block ?? code) parts.push(make('code', {}, block ?? code));
    else if (bold) parts.push(make('strong', {}, ...inline(bold)));
    else if (underlined) parts.push(make('u', {}, ...inline(underlined)));
    else if (struck) parts.push(make('s', {}, ...inline(struck)));
    else if (spoiler) parts.push(make('span', { className: 'spoiler', tabIndex: 0 }, ...inline(spoiler)));
    else if (italic) parts.push(make('em', {}, ...inline(italic)));
    else if (address ?? link) {
      const properties = { href: address ?? link, target: '_blank', rel: 'noreferrer' };
      parts.push(make('a', properties, label ?? link));
    } else if (kind) parts.push(mention(kind, id));
    else parts.push(date(Number(seconds) * 1000, format));
  }
  parts.push(text.slice(end));
  return parts;
}

/** Name of a person, role or channel; the number until it is known. */
function mention(kind, id) {
  const sign = kind === '#' ? '#' : '@';
  const element = make('strong', {}, sign + id);
  const lists = { '#': 'channels', '@&': 'roles' };
  const name = lists[kind]
    ? remember(lists[kind]).then((all) => all.find((entry) => entry.id === id)?.name)
    : remember(`people/${id}`).then((person) => person.name);
  name.then((found) => { if (found) element.textContent = sign + found; }).catch(() => {});
  return element;
}

function date(time, format) {
  const day = { dateStyle: 'medium' }, clock = { timeStyle: 'short' };
  const options = { d: day, D: day, t: clock, T: clock }[format] ?? { ...day, ...clock };
  const language = document.documentElement.lang;
  const shown = new Date(time);
  if (Number.isNaN(shown.getTime())) return '?';
  if (format !== 'R') return make('time', {}, shown.toLocaleString(language, options));
  const minutes = (time - Date.now()) / 60000;
  const [unit, size] = Math.abs(minutes) < 60 ? ['minute', 1]
    : Math.abs(minutes) < 1440 ? ['hour', 60] : ['day', 1440];
  const relative = new Intl.RelativeTimeFormat(language).format(Math.round(minutes / size), unit);
  return make('time', { title: shown.toLocaleString(language) }, relative);
}

/** Headings, small print, quotes and lists are marked at the line start. */
function formatted(text) {
  const result = make('div', { className: 'text' });
  // Blocks of code may contain several lines and stay together.
  for (const part of text.split(/(```[\s\S]+?```)/)) {
    if (part.startsWith('```')) {
      result.append(make('div', {}, ...inline(part)));
      continue;
    }
    for (const line of part.split('\n')) {
      const [, mark = '', rest] = line.match(/^(#{1,3} |-# |> |[-•] )?(.*)$/);
      const heading = mark.startsWith('#') ? (mark.length > 2 ? 'h3' : 'h2') : 'div';
      const className = { '-# ': 'small', '> ': 'quote', '- ': 'item', '• ': 'item' }[mark] ?? '';
      const bullet = className === 'item' ? '• ' : '';
      result.append(make(heading, { className }, bullet, ...inline(rest)));
    }
  }
  return result;
}

// ---- Buttons and menus ----------------------------------------------------

/** Sends a click or a choice and shows what the server answers. */
async function act(id, values = []) {
  await busy(async () => show(await request('page', JSON.stringify({ id, values }))));
}

/** One request at a time, so that a double click cannot act twice. */
let working = false;
async function busy(work) {
  if (working) return;
  working = true;
  document.body.setAttribute('aria-busy', 'true');
  try {
    await work();
  } catch (error) {
    if (error.status === 401) await signIn(error.message);
    else notice(error.message);
  } finally {
    working = false;
    document.body.removeAttribute('aria-busy');
  }
}

function notice(text = '') {
  byId('notice').hidden = !text;
  byId('notice').replaceChildren(...inline(text));
  if (text) byId('notice').scrollIntoView({ block: 'nearest' });
}

function show(answer) {
  notice(answer.message);
  if (answer.form) openForm(answer.form);
  if (!answer.page) return;
  const { text, rows, picture } = answer.page;
  const parts = [formatted(text)];
  if (picture) parts.push(make('img', { src: picture.data, alt: picture.description }));
  for (const row of rows) {
    const components = row.components.filter((c) => c.custom_id !== 'wm:p:show:0');
    if (components.length) parts.push(make('div', { className: 'row' }, ...components.map(pageComponent)));
  }
  byId('page').replaceChildren(...parts);
  window.scrollTo(0, 0);
}

function pageComponent(component) {
  if (component.type === BUTTON) {
    const button = make('button', {
      className: BUTTON_STYLES[component.style] ?? '',
      disabled: component.disabled ?? false,
      onclick: () => (component.url
        ? window.open(component.url, '_blank', 'noreferrer')
        : act(component.custom_id)),
    }, component.label ?? '');
    return button;
  }
  const menu = choices(component);
  const holder = make('div', { className: 'menu' }, menu.element);
  if (menu.several) {
    // Several choices are sent together, not after every single one.
    const save = make('button', { onclick: () => act(component.custom_id, menu.values()) },
      t('Übernehmen', 'Apply'));
    holder.append(make('div', { className: 'row' }, save));
  } else {
    menu.onChoice(() => act(component.custom_id, menu.values()));
  }
  return holder;
}

/** A menu: its element, and a function that returns the chosen values. */
function choices(menu) {
  const name = menu.placeholder ?? '';
  if (menu.type === CHOICES) {
    return (menu.max_values ?? 1) > 1 || menu.min_values === 0
      ? checkboxes(menu, name)
      : singleChoice(name, menu.options);
  }
  if (menu.type === PEOPLE) return peopleSearch(name);
  return serverChoice(menu, name);
}

function singleChoice(name, options) {
  const element = make('select', { ariaLabel: name });
  fill(element, name, options);
  return {
    element,
    several: false,
    values: () => (element.value ? [element.value] : []),
    onChoice: (react) => { element.onchange = react; },
  };
}

/** Options of a menu; the first one means that nothing is chosen. */
function fill(select, name, options) {
  const entries = options.map((option) => make('option', {
    value: option.value,
    selected: option.default ?? false,
  }, option.description ? `${option.label} – ${option.description}` : option.label));
  select.replaceChildren(make('option', { value: '' }, name || '…'), ...entries);
}

function checkboxes(menu, name) {
  const boxes = menu.options.map((option) => make('input', {
    type: 'checkbox', value: option.value, checked: option.default ?? false,
  }));
  const lines = menu.options.map((option, index) => {
    const label = make('span', {}, option.label);
    if (option.description) label.append(make('small', {}, option.description));
    return make('label', { className: 'choice' }, boxes[index], label);
  });
  return {
    element: make('fieldset', {}, ...(name === '…' ? [] : [make('legend', {}, name)]), ...lines),
    several: true,
    values: () => boxes.filter((box) => box.checked).map((box) => box.value),
  };
}

/** Several roles of the server. */
function severalRoles(menu, name) {
  const chosen = new Set((menu.default_values ?? []).map((value) => value.id));
  const element = make('div', {});
  let list = { values: () => [...chosen] };
  remember('roles').then((all) => {
    const options = all.map((role) => (
      { value: role.id, label: role.name, default: chosen.has(role.id) }));
    list = checkboxes({ options }, name);
    element.replaceChildren(list.element);
  }).catch((error) => notice(error.message));
  return { element, several: true, values: () => list.values() };
}

/** Roles or channels of the server. */
function serverChoice(menu, name) {
  if (menu.type === ROLES && menu.max_values > 1) return severalRoles(menu, name);
  const current = menu.default_values?.[0]?.id;
  const known = current ? [{ value: current, label: '…', default: true }] : [];
  const choice = singleChoice(name, known);
  const wantsForum = menu.channel_types?.includes(FORUM) ?? false;
  remember(menu.type === ROLES ? 'roles' : 'channels').then((all) => {
    const fitting = all.filter((entry) => menu.type === ROLES || entry.forum === wantsForum);
    const options = fitting.map((entry) => (
      { value: entry.id, label: entry.name, default: entry.id === choice.element.value }));
    fill(choice.element, name, options);
  }).catch((error) => notice(error.message));
  // Once something is chosen, the menu itself no longer says what it is for.
  const label = make('label', {}, make('small', {}, name), choice.element);
  return { ...choice, element: label };
}

/** Search field with the people found below it. */
function peopleSearch(name) {
  const choice = singleChoice(t('Zuerst den Namen eintippen', 'Type the name first'), []);
  let latest = 0;
  const search = make('input', {
    type: 'search',
    placeholder: name,
    ariaLabel: t('Name der Person', 'Name of the person'),
    oninput: () => {
      const current = ++latest;
      // Wait until the typing pauses.
      setTimeout(async () => {
        if (current !== latest) return;
        try {
          const found = await request(`people?search=${encodeURIComponent(search.value)}`);
          if (current !== latest) return;
          const options = found.map((entry) => ({ value: entry.id, label: entry.name }));
          const title = found.length ? t('Person wählen', 'Choose a person') : t('Niemand gefunden', 'Nobody found');
          fill(choice.element, title, options);
        } catch (error) { notice(error.message); }
      }, 300);
    },
  });
  return { ...choice, element: make('div', {}, search, choice.element) };
}

// ---- Forms ----------------------------------------------------------------

function openForm(form) {
  const readers = [];
  const files = [];
  const parts = form.fields.map((component) => {
    if (component.type === PLAIN_TEXT) return formatted(component.content);
    if (component.type !== LABEL) return '';
    const inner = component.component;
    const [element, read] = formField(inner);
    if (inner.type === FILE) files.push(element);
    else readers.push([inner.custom_id, read]);
    const title = make('span', {}, component.label);
    const hint = component.description ? [make('small', {}, component.description)] : [];
    // A group of checkboxes has labels of its own.
    const tag = ['FIELDSET', 'DIV', 'LABEL'].includes(element.tagName) ? 'div' : 'label';
    return make(tag, { className: 'field' }, title, ...hint, element);
  });
  const problem = make('p', { className: 'error' });
  problem.setAttribute('role', 'alert');
  const dialog = byId('dialog');
  const send = make('button', { className: 'primary' }, t('Absenden', 'Submit'));
  const cancel = make('button', { type: 'button', onclick: () => dialog.close() }, t('Abbrechen', 'Cancel'));
  const element = make('form', {
    onsubmit: (event) => {
      event.preventDefault();
      busy(async () => {
        problem.textContent = '';
        send.disabled = true;
        try {
          await submit(form.id, readers, files, problem);
        } catch (error) {
          if (error.status === 401) throw error;
          problem.textContent = error.message;
        } finally {
          send.disabled = false;
        }
      });
    },
  }, make('h2', {}, form.title), ...parts, problem, make('div', { className: 'row' }, send, cancel));
  dialog.replaceChildren(element);
  if (!dialog.open) dialog.showModal();
}

async function submit(id, readers, files, problem) {
  const file = files[0]?.files[0];
  if (file) await request('upload', file);
  const fields = Object.fromEntries(readers.map(([name, read]) => [name, read()]));
  const answer = await request('page', JSON.stringify({ id, fields, file: Boolean(file) }));
  if (answer.message && !answer.page) {
    // The form stays open, so nothing has to be typed again.
    problem.textContent = answer.message;
    return;
  }
  if (!answer.form) byId('dialog').close();
  show(answer);
}

/** An input element and a function that returns its values. */
function formField(field) {
  // Discord's default: everything must be filled in.
  const required = field.required ?? true;
  if (field.type === TEXT_INPUT) {
    const element = make(field.style === 2 ? 'textarea' : 'input', {
      value: field.value ?? '', placeholder: field.placeholder ?? '', required,
    });
    if (field.max_length) element.maxLength = field.max_length;
    return [element, () => [element.value]];
  }
  if (field.type === FILE) return [make('input', { type: 'file', required })];
  const menu = choices(field);
  const select = menu.element.querySelector?.('select') ?? menu.element;
  if (select.tagName === 'SELECT') select.required = required;
  return [menu.element, menu.values];
}

// ---- Signing in -----------------------------------------------------------

async function signIn(reason = '') {
  byId('menu').hidden = true;
  byId('dialog').close();
  notice();
  const code = make('input', {
    required: true, autocomplete: 'one-time-code', maxLength: 20, spellcheck: false, placeholder: 'ABCD-EFGH',
  });
  const hint = t(
    'In Discord `/westmarch` eingeben, dann „Webseite“ und „Code zum Anmelden“ wählen.',
    'Enter `/westmarch` in Discord, then choose "Website" and "Code for signing in".',
  );
  const form = make('form', {
    onsubmit: (event) => {
      event.preventDefault();
      busy(async () => {
        await start(await request('login', JSON.stringify({ code: code.value })));
      });
    },
  },
  make('h1', {}, t('Anmelden', 'Sign in')),
  make('p', { className: 'error' }, reason),
  make('p', {}, ...inline(hint)),
  make('label', { className: 'field' }, make('span', {}, t('Code aus Discord', 'Code from Discord')), code),
  make('button', { className: 'primary' }, t('Anmelden', 'Sign in')));
  byId('page').replaceChildren(form);
  code.focus();
}

async function start(person) {
  const answer = await request('page', JSON.stringify({ id: 'wm:home:0:0' }));
  byId('menu').hidden = false;
  // Its settings are for administrators, and not available on the internet.
  byId('website').hidden = !person.admin;
  show(answer);
}

async function open() {
  const info = await request('info');
  german = info.language === 'de';
  document.documentElement.lang = info.language;
  byId('home').textContent = t('Hauptmenü', 'Main menu');
  byId('home').onclick = () => act('wm:home:0:0');
  byId('website').textContent = t('Webseite', 'Website');
  byId('website').onclick = () => act('wm:s:ask-website:0');
  byId('logout').textContent = t('Abmelden', 'Sign out');
  byId('logout').onclick = () => busy(async () => {
    await request('logout', '{}');
    remembered.clear();
    await signIn();
  });
  let person;
  try {
    person = await request('me');
  } catch (error) {
    if (error.status !== 401) throw error;
    await signIn();
    return;
  }
  await start(person);
}

busy(open);
