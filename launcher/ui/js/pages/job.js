// Driver job: the player makes bus companies, each with lines of its own, joins one and
// drives its shifts for pay. The Drive page is the ordinary mode and knows nothing of it;
// only a game started from here counts (`--job`, see crates/omsi-job).

import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { S, useStore, set, toast, remembered, remember } from '../store.js';
import { t, longDate, hhmm } from '../i18n.js';
import { call, on } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Field, Input, Select, Segmented, Empty, Notice, PageHead, Tag, Search, Spinner, useConfirm } from '../ui.js';
import { busName, busFile, mapName, unpackLines, fitDateToMap, depotBusOf, start, realTime, realDate } from '../data.js';
import { BusPicker } from './bus-picker.js';
import { depotRun, hms, duration } from './drive.js';
import { RouteMap } from '../routemap.js';
import { offers, shareLines, shiftSpan } from './job-model.js';

const won = (n) => t('{n} won', { n: Math.round(n || 0).toLocaleString() });
// (minutes before the first departure that a shift begins)
const EARLY = 10;
const REAL_CLOCK = 'Switch off the real time and the real date in the settings: a shift has its own day and time.';

const mapInfo = (file) => S.maps?.find((m) => m.file === file);
const busInfo = (file) => S.vehicles?.find((v) => busFile(v.file) === busFile(file));

async function load() {
  try {
    const before = S.job;
    set({ job: await call('job_get'), errors: { ...S.errors, job: null } });
    // (signed off at the counter in the game with too many penalty points)
    if (S.job.dismissed) toast(t('Too many penalty points: {name} dismissed you.', { name: before?.companies.find((c) => c.id === before.employed?.company)?.name || '' }), 'error', 12000);
  } catch (e) {
    set({ errors: { ...S.errors, job: e.message } });
  }
}

/** A change of the job; true when it was made. */
async function change(cmd, args) {
  try {
    set({ job: await call(cmd, args) });
    return true;
  } catch (e) {
    toast(t(e.message), 'error');
    return false;
  }
}

/** The lines of `map` on `date`: `{ list, loading, error }`. */
function useLines(map, date) {
  const [state, setState] = useState({ list: null, loading: true, error: null });
  useEffect(() => {
    if (!map) return;
    let gone = false;
    setState({ list: null, loading: true, error: null });
    call('lines', { map, date }).then(
      (v) => gone || setState({ list: unpackLines(v), loading: false, error: null }),
      (e) => gone || setState({ list: null, loading: false, error: e.message }),
    );
    return () => {
      gone = true;
    };
  }, [map, date]);
  return state;
}

/** What every game of the job is started with: the company's bus on the day of the shift, the
 * clock ten minutes before `dep`. */
async function jobDuty(company, shift, dep) {
  const c = S.choice;
  const own = company?.bus && busInfo(company.bus);
  const bus = own ? own.file : c.bus;
  const numbers = own?.numbers || [];
  const hof = await call('default_hof', { map: mapInfo(company.map) || null, bus: busInfo(bus) || null, date: shift.date, line: shift.line }).catch(() => '');
  return {
    map: company.map,
    bus,
    hof: hof || null,
    entry: -1,
    time: hhmm(Math.max(0, Math.floor(dep / 60) - EARLY)),
    date: shift.date,
    schedule: true,
    passengers: true,
    on_foot: false,
    charter: null,
    season: null,
    lan: 'off',
    lan_ws_fallback: null,
    session_buses: null,
    ...(own ? { paint: company.paint || null, plate: null, setvars: null, depot: null, number: numbers.length ? numbers[Math.floor(Math.random() * numbers.length)][0] : null } : { depot: depotBusOf(c)?.id || null }),
  };
}

/** The game started for the shift's next trip. */
async function drive(job, company) {
  const { shift } = job;
  const trip = shift.trips[job.driven.indexOf(false)];
  return start({ ...(await jobDuty(company, shift, trip.dep)), job: shift.id, line: shift.line, tour: shift.tour, trip: String(trip.index), whole_tour: true });
}

/** The game started in the company's building, where one of `offered` is taken. */
async function goToWork(company, offered, date) {
  if (!(await change('job_attend', { offers: offered.map((x) => ({ ...x, date })) }))) return null;
  return start({ ...(await jobDuty(company, { ...offered[0], date }, offered[0].trips[0].dep)), job_office: true, line: null, tour: null, trip: null, whole_tour: false });
}

/** The place of the company's building, picked on the map. */
function BasePicker({ map, date, base, onPick, onClose }) {
  const [at, setAt] = useState(base);
  const editor = {
    fit: false,
    chain: [],
    reach: null,
    marks: at ? [{ at, letter: '', name: t('Company building') }] : [],
    onStop: (_id, _e, b) => b && setAt(b.at),
    onPoint: setAt,
  };
  return html`<${Dialog} wide title="Company building" onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} />
      <${Button} kind="primary" icon="check" label="Put it here" disabled=${!at} onClick=${() => (onPick(at), onClose())} />`}>
    <p class="small muted" style="margin:0 0 10px">${t('Click an open place beside a road.')}</p>
    <${RouteMap} map=${map} date=${date} trip="" height=${460} editor=${editor} />
  </${Dialog}>`;
}

/** A company made or changed. */
function CompanyDialog({ company, map, lines, date, onClose }) {
  const [c, setC] = useState(company);
  const [q, setQ] = useState('');
  const [picking, setPicking] = useState(false);
  const [placing, setPlacing] = useState(false);
  const put = (patch) => setC({ ...c, ...patch });
  const number = (k) => (v) => put({ [k]: Math.max(0, Math.round(Number(v) || 0)) });
  const flip = (name) => put({ lines: c.lines.includes(name) ? c.lines.filter((x) => x !== name) : [...c.lines, name] });
  const ql = q.trim().toLowerCase();
  const all = (lines.list || []).filter((l) => l.user_allowed && l.tours.length);
  const shown = all.filter((l) => !ql || `${l.name} ${l.termini.join(' ')}`.toLowerCase().includes(ql));
  const save = async () => (await change('job_company_save', { company: { ...c, map: c.map || map } })) && onClose();
  if (picking) return html`<${BusPicker} title="Company bus" yes="Use this bus" onTake=${({ bus, paint }) => put({ bus, paint: paint || '' })} onClose=${() => setPicking(false)} />`;
  if (placing) return html`<${BasePicker} map=${c.map || map} date=${date} base=${c.base} onPick=${(base) => put({ base })} onClose=${() => setPlacing(false)} />`;
  return html`<${Dialog} wide title=${c.id ? 'Edit the company' : 'New company'} onClose=${onClose} footer=${html`
      <${Button} label="Cancel" onClick=${onClose} />
      <${Button} kind="primary" icon="check" label="Save" disabled=${!c.name.trim() || !c.lines.length} onClick=${save} />`}>
    <div class="stack">
      <div class="grid-2">
        <${Field} label="Company name"><${Input} value=${c.name} maxlength="40" autofocus onInput=${(name) => put({ name })} /></${Field}>
        <${Field} label="Career points to apply"><${Input} type="number" min="0" value=${c.need} onInput=${number('need')} /></${Field}>
        <${Field} label="Hourly wage"><${Input} type="number" min="0" step="100" value=${c.wage} onInput=${number('wage')} /></${Field}>
        <${Field} label="Pay per trip"><${Input} type="number" min="0" step="100" value=${c.trip_pay} onInput=${number('trip_pay')} /></${Field}>
      </div>
      <${Field} label="Company bus">
        <div class="row">
          <span class="grow ellipsis">${c.bus ? busName(c.bus) : html`<span class="muted">${t('The bus chosen under Drive')}</span>`}</span>
          ${c.bus && html`<${Button} small label="Clear" onClick=${() => put({ bus: '', paint: '' })} />`}
          <${Button} small icon="bus" label="Choose a bus" disabled=${!S.vehicles?.length} onClick=${() => setPicking(true)} />
        </div>
      </${Field}>
      <${Field} label="Company building" help="With a building you go to work on foot: take a shift at its counter and walk out to your bus.">
        <div class="row">
          <span class="grow">${c.base ? t('Placed on the map') : html`<span class="muted">${t('None')}</span>`}</span>
          ${c.base && html`<${Button} small label="Clear" onClick=${() => put({ base: null })} />`}
          <${Button} small icon="map" label="Choose on the map" onClick=${() => setPlacing(true)} />
        </div>
      </${Field}>
      <${Field} label=${t('Lines ({n} chosen)', { n: c.lines.length })}>
        <div class="row" style="margin-bottom:8px">
          <div class="grow"><${Search} value=${q} onInput=${setQ} placeholder="Search lines" /></div>
          <${Button} small label="Choose all" onClick=${() => put({ lines: [...new Set([...c.lines, ...shown.map((l) => l.name)])] })} />
          <${Button} small label="Clear" onClick=${() => put({ lines: [] })} />
        </div>
        ${lines.loading ? html`<${Spinner} />` : lines.error ? html`<${Notice} kind="danger">${t(lines.error)}</${Notice}>` : html`<div class="job-lines">
          ${shown.map((l) => html`<label key=${l.name} class=${'list-item' + (c.lines.includes(l.name) ? ' on' : '')}>
            <input type="checkbox" checked=${c.lines.includes(l.name)} onChange=${() => flip(l.name)} />
            <span class="line-badge">${l.name}</span>
            <span class="grow ellipsis sub">${l.termini.join(' - ')}</span>
          </label>`)}
          ${!shown.length && html`<${Empty} icon="route" text="No lines found" />`}
        </div>`}
      </${Field}>
    </div>
  </${Dialog}>`;
}

function CompanyRow({ c, job, onEdit, ask }) {
  const mine = job.employed?.company === c.id;
  const barred = job.past.some((p) => p.company === c.id && p.dismissed);
  const short = c.need - job.standing.points;
  const why = barred ? 'You were dismissed here' : short > 0 ? t('{n} career points short', { n: short }) : '';
  const remove = async () => {
    if (await ask({ title: 'Delete the company', text: t('{name} is deleted. What you earned there stays.', { name: c.name }), yes: 'Delete', danger: true })) change('job_company_remove', { id: c.id });
  };
  const join = async () => {
    if (await ask({ title: 'Join the company', text: t('You start at {name} as a trainee.', { name: c.name }), yes: 'Join the company' })) change('job_join', { id: c.id });
  };
  return html`<div class="job-company">
    <div class="grow" style="min-width:220px">
      <div class="row wrap"><b>${c.name}</b>${mine && html`<${Tag} kind="accent">${t('Your company')}</${Tag}>`}</div>
      <div class="row wrap job-badges">${c.lines.slice(0, 14).map((l) => html`<span class="line-badge">${l}</span>`)}${c.lines.length > 14 && html`<span class="muted small">+${c.lines.length - 14}</span>`}</div>
      <div class="muted small">${[`${t('Hourly wage')} ${won(c.wage)}`, `${t('Pay per trip')} ${won(c.trip_pay)}`, c.need > 0 && `${t('Career points to apply')} ${c.need}`].filter(Boolean).join(', ')}</div>
    </div>
    ${why && !job.employed && html`<span class="muted small">${t(why)}</span>`}
    ${!job.employed && html`<${Button} small kind="primary" label="Join the company" disabled=${!!why} onClick=${join} />`}
    <${Button} small icon="edit" title="Edit the company" disabled=${mine && !!job.shift} onClick=${onEdit} />
    <${Button} small icon="trash" title="Delete the company" disabled=${mine} onClick=${remove} />
  </div>`;
}

function Companies({ job, map, lines, date, ask }) {
  const [editing, setEditing] = useState(null);
  const [busy, setBusy] = useState(false);
  const list = job.companies.filter((c) => c.map === map);
  const make = async () => {
    setBusy(true);
    const terms = [[12000, 500, 0], [13500, 800, 40], [15500, 1200, 120]];
    for (const [i, names] of shareLines(lines.list, 3).entries()) {
      const [wage, trip_pay, need] = terms[i];
      if (!(await change('job_company_save', { company: { name: t('Bus company {n}', { n: i + 1 }), map, lines: names, wage, trip_pay, need } }))) break;
    }
    setBusy(false);
  };
  const fresh = { id: '', name: '', map, lines: [], wage: 12000, trip_pay: 500, need: 0, bus: '', paint: '', base: null };
  return html`<${Card} title="Companies" actions=${html`<${Button} small icon="plus" label="New company" onClick=${() => setEditing(fresh)} />`}>
    ${!list.length
      ? html`<${Empty} icon="users" text="No company runs on this map yet.">
          <${Button} label="Share the lines among companies" disabled=${busy || !shareLines(lines.list, 3).length} onClick=${make} />
        </${Empty}>`
      : html`<div class="job-list">${list.map((c) => html`<${CompanyRow} key=${c.id} c=${c} job=${job} ask=${ask} onEdit=${() => setEditing(c)} />`)}</div>`}
    ${lines.error && html`<${Notice} kind="danger">${t(lines.error)}</${Notice}>`}
    ${editing && html`<${CompanyDialog} company=${editing} map=${map} lines=${lines} date=${date} onClose=${() => setEditing(null)} />`}
  </${Card}>`;
}

/** The shift under way: its trips, the start of the next one and the end of the day. */
function ShiftCard({ job, company, ask }) {
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const { shift, driven } = job;
  const left = driven.filter((x) => !x).length;
  const running = s.poll.instances?.length > 0;
  const bus = company?.bus || s.choice.bus;
  const clock = realTime() || realDate();
  const go = async () => {
    setBusy(true);
    await drive(job, company);
    setBusy(false);
  };
  const end = async () => {
    if (left && !(await ask({ title: 'Sign off early', text: t('{n} trips are not driven. Leaving now costs 3 penalty points.', { n: left }), yes: 'Sign off', danger: true }))) return;
    const pay = job.recent.filter((r) => r.shift === shift.id).reduce((sum, r) => sum + r.pay, 0);
    if (!(await change('job_shift_end'))) return;
    if (S.job.dismissed) toast(t('Too many penalty points: {name} dismissed you.', { name: company?.name || '' }), 'error', 12000);
    else toast(t('Signed off. Earned today: {pay}', { pay: won(pay) }), 'ok', 8000);
  };
  return html`<${Card} title="Shift today" hint=${longDate(shift.date)} actions=${html`<span class="line-badge">${shift.line}</span>`}>
    <div class="stack">
      <table class="table"><tbody>${shift.trips.map((x, i) => html`<tr class=${driven[i] ? 'past' : ''}>
        <td class="num">${hms(x.dep)}</td><td>${x.from} - ${x.to}</td><td class="num">${hms(x.arr)}</td>
        <td>${driven[i] ? html`<${Icon} name="check" size=${16} />` : ''}</td>
      </tr>`)}</tbody></table>
      ${clock && left > 0 && html`<${Notice} kind="warn">${t(REAL_CLOCK)}</${Notice}>`}
      <div class="row wrap">
        <span class="muted small grow">${t('Bus')}: ${bus ? busName(bus) : t('None')}</span>
        <${Button} kind=${left ? '' : 'primary'} label="Sign off" disabled=${running} onClick=${end} />
        ${left > 0 && html`<${Button} kind="primary" icon="play" label=${left === driven.length ? 'Start driving' : 'Drive the next trip'} disabled=${busy || running || clock || !bus} onClick=${go} />`}
      </div>
    </div>
  </${Card}>`;
}

const LENGTHS = [[2, 'Short (2 trips)'], [4, 'Normal (4 trips)'], [0, 'Whole tour']];

/** The shifts the company offers on the working day. */
function OffersCard({ company, lines, date }) {
  const [length, setLength] = useState(() => Number(remembered('job-length', '2')));
  const s = useStore();
  const [busy, setBusy] = useState(false);
  const { standing } = s.job;
  const clock = realTime() || realDate();
  const bus = company.bus || s.choice.bus;
  const running = s.poll.instances?.length > 0;
  const list = lines.list ? offers(lines.list, company, { length, count: standing.offers, seed: `${company.id}|${date}`, skip: depotRun }) : [];
  const go = async () => {
    setBusy(true);
    await goToWork(company, list, date);
    setBusy(false);
  };
  return html`<${Card} title="Shifts to choose from" hint=${longDate(date)} actions=${html`<${Button} small label="Day off" title="Go on to the next day" onClick=${() => change('job_rest', { date })} />`}>
    <div class="stack">
      <${Segmented} value=${length} options=${LENGTHS} onChange=${(v) => (setLength(v), remember('job-length', String(v)))} />
      ${company.base && list.length > 0 && html`
        ${clock && html`<${Notice} kind="warn">${t(REAL_CLOCK)}</${Notice}>`}
        <div class="row wrap">
          <span class="muted small grow">${t('Take one of these at the counter in the building, or take one here and start at the bus.')}</span>
          <${Button} kind="primary" icon="user" label="Go to the company building" disabled=${busy || clock || running || !bus} onClick=${go} />
        </div>`}
      ${lines.loading && html`<${Spinner} />`}
      ${lines.error && html`<${Notice} kind="danger">${t(lines.error)}</${Notice}>`}
      ${lines.list && !list.length && html`<${Empty} icon="calendar" text="The company runs no line on this day." />`}
      <div class="job-list">${list.map((x) => html`<div class="job-company" key=${`${x.line}|${x.tour}|${x.trips[0].index}`}>
        <span class="line-badge">${x.line}</span>
        <div class="grow" style="min-width:200px">
          <b>${hms(x.trips[0].dep)} - ${hms(x.trips[x.trips.length - 1].arr)}</b>
          <div class="muted small">${t('Tour')} ${x.tour}, ${t('{n} trips', { n: x.trips.length })}, ${duration(shiftSpan(x))}</div>
          <div class="muted small ellipsis">${x.trips[0].from} - ${x.trips[0].to}</div>
        </div>
        <${Button} small kind=${company.base ? '' : 'primary'} label="Take this shift" disabled=${running} onClick=${() => change('job_shift_start', { shift: { ...x, date } })} />
      </div>`)}</div>
    </div>
  </${Card}>`;
}

function Log({ job }) {
  if (!job.recent.length) return null;
  const name = (id) => job.companies.find((c) => c.id === id)?.name || job.past.find((p) => p.company === id)?.name || '';
  const word = { arrived: 'Finished', left: 'Signed off early', skipped: 'Skipped', given_up: 'Given up' };
  return html`<${Card} title="Work log">
    <table class="table">
      <thead><tr><th>${t('Date')}</th><th>${t('Company')}</th><th>${t('Trip')}</th><th>${t('Result')}</th><th>${t('Score')}</th><th>${t('Pay')}</th><th>${t('Penalty points')}</th></tr></thead>
      <tbody>${job.recent.map((r) => html`<tr>
        <td class="muted num">${r.date}</td><td>${name(r.company)}</td>
        <td><span class="line-badge">${r.line}</span> ${r.how === 'left' ? '' : `${hms(r.dep)} ${r.to}`}</td>
        <td>${t(word[r.how] || r.how)}</td>
        <td class="num">${r.how === 'arrived' ? r.score : '-'}</td><td class="num">${won(r.pay)}</td>
        <td class="num">${r.penalty > 0 ? `+${r.penalty}` : r.penalty}</td>
      </tr>`)}</tbody>
    </table>
  </${Card}>`;
}

export function JobPage() {
  const s = useStore();
  const [ask, confirm] = useConfirm();
  const [picked, setPicked] = useState(() => remembered('job-map', '') || s.choice.map);
  useEffect(() => {
    load();
    window.addEventListener('focus', load);
    const stop = on('games-ended', load);
    return () => {
      window.removeEventListener('focus', load);
      stop();
    };
  }, []);
  const job = s.job;
  const company = job?.employed && job.companies.find((c) => c.id === job.employed.company);
  const map = company?.map || picked;
  const date = (company && job.days[company.id]) || fitDateToMap(s.choice.date, map);
  const lines = useLines(job ? map : null, date);
  if (!job) return html`<${PageHead} title="Driver job" />${s.errors.job ? html`<${Notice} kind="danger">${t(s.errors.job)}</${Notice}>` : html`<${Spinner} />`}`;
  const st = job.standing;
  const leave = async () => {
    if (await ask({ title: 'Leave the company', text: t('Your rank at {name} is lost. Your career points and pay stay.', { name: company.name }), yes: 'Leave the company', danger: true })) change('job_leave');
  };
  const tiles = [
    ...(company ? [['Company', company.name], ['Rank', t(st.rank_name)]] : []),
    ['Total pay', won(st.earned)],
    ['Career points', st.points],
    ...(company ? [['Penalty points', `${st.penalty} / ${st.penalty_limit}`], ['Average score', st.score ?? '-']] : []),
  ];
  return html`
    <${PageHead} title="Driver job" actions=${company && html`<${Button} label="Leave the company" disabled=${!!job.shift} onClick=${leave} />`} />
    <div class="stack">
      ${s.errors.job && html`<${Notice} kind="danger">${t(s.errors.job)}</${Notice}>`}
      <div class="stats">${tiles.map(([label, value]) => html`<div class="stat"><div class="muted small">${t(label)}</div><b class="ellipsis" title=${value}>${value}</b></div>`)}</div>
      ${company && st.next_rank_trips != null && html`<div class="muted small">${t('{n} more trips to the next rank', { n: st.next_rank_trips })}</div>`}
      ${company
        ? job.shift ? html`<${ShiftCard} job=${job} company=${company} ask=${ask} />` : html`<${OffersCard} company=${company} lines=${lines} date=${date} />`
        : html`<${Card}><${Field} label="Map"><${Select} raw value=${picked} options=${(s.maps || []).map((m) => [m.file, mapName(m.file)])} onChange=${(v) => (setPicked(v), remember('job-map', v))} /></${Field}></${Card}>`}
      <${Companies} job=${job} map=${map} lines=${lines} date=${date} ask=${ask} />
      <${Log} job=${job} />
    </div>
    ${confirm}`;
}
