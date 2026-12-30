// Maps from tables: a folder of CSV files (docs/MAP_MAKER.md) becomes a map with one button.
// The page lists the folders, makes a new one with the example town in it, makes the map, and
// shows it from above with what its tables get wrong, by file and line.

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { set, toast } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Dialog, Empty, Field, Input, Notice, PageHead, Spinner } from '../ui.js';
import { choose } from '../data.js';

const problem = (e) => toast(e.message || String(e), 'error');

function Issue({ issue }) {
  const at = issue.line > 0 ? t('{file}, line {line}', { file: issue.file, line: issue.line }) : issue.file;
  return html`<div class="map-issue"><${Icon} name=${issue.error ? 'alert' : 'info'} size=${16} /><div class="grow selectable"><b>${at}</b><div>${issue.text}</div></div></div>`;
}

function Made({ report }) {
  const errors = report.issues.filter((i) => i.error).length;
  const figures = [
    [t('Roads'), `${report.road_km.toFixed(1)} km`],
    [t('Junctions'), report.junctions],
    [t('Traffic lights'), report.signals],
    [t('Stops'), report.stops],
    [t('Lines'), report.lines],
    [t('Trips a day'), report.trips],
  ];
  // (the picture is the program's own; the names in it are escaped where it is drawn)
  return html`<div class="stack">
    ${!report.map && html`<${Notice} kind="danger">${t('No map could be made from these tables.')}</${Notice}>`}
    ${report.map && errors > 0 && html`<${Notice} kind="warn">${t('The map was made without the rows marked below.')}</${Notice}>`}
    ${report.preview && html`<div class="map-preview" role="img" aria-label=${report.name} dangerouslySetInnerHTML=${{ __html: report.preview }} />`}
    ${report.map && html`<dl class="map-figures">${figures.map(([k, v]) => html`<div><dt>${k}</dt><dd>${v}</dd></div>`)}</dl>`}
    ${report.issues.map((issue) => html`<${Issue} issue=${issue} />`)}
  </div>`;
}

export function MapMakerPage() {
  const [list, setList] = useState(null);
  const [name, setName] = useState(null);
  const [busy, setBusy] = useState('');
  const [made, setMade] = useState({});
  const read = () => call('map_projects').then(setList).catch((e) => (setList([]), problem(e)));
  useEffect(() => { read(); }, []);
  const make = async (project) => {
    setBusy(project.name);
    try {
      const report = await call('map_project_make', { name: project.name });
      setMade((m) => ({ ...m, [project.name]: report }));
      if (report.map) set({ maps: await call('maps') });
    } catch (e) {
      problem(e);
    }
    setBusy('');
  };
  const create = async () => {
    try {
      const project = await call('map_project_create', { name });
      setName(null);
      await read();
      make(project);
    } catch (e) {
      problem(e);
    }
  };
  const drive = (report) => {
    choose({ map: report.map });
    set({ page: 'drive' });
  };
  const add = html`<${Button} kind="primary" icon="plus" label="New map" onClick=${() => setName('')} />`;
  return html`
    <${PageHead} title="Map maker" text="Write roads, stops and lines in CSV files and make a map of them." actions=${add} />
    ${list == null && html`<div class="row muted"><${Spinner} /></div>`}
    ${list?.length === 0 && html`<${Card}><${Empty} icon="map" title="No map of your own yet" text="A new map starts with a small town you can change." /></${Card}>`}
    <div class="stack">
      ${(list || []).map((p) => {
        const report = made[p.name];
        return html`<${Card} key=${p.name} title=${p.name} actions=${html`
            <${Button} icon="folder" label="Open the tables" onClick=${() => call('open_path', { path: p.path }).catch(problem)} />
            <${Button} kind=${report?.map ? '' : 'primary'} icon="refresh" label="Make the map" disabled=${!!busy} onClick=${() => make(p)} />
            ${report?.map && html`<${Button} kind="primary" icon="play" label="Drive" onClick=${() => drive(report)} />`}`}>
          ${busy === p.name ? html`<div class="row muted"><${Spinner} />${t('Making the map')}</div>` : report ? html`<${Made} report=${report} />` : html`<p class="muted selectable">${p.path}</p>`}
        </${Card}>`;
      })}
    </div>
    ${name != null && html`<${Dialog} title="New map" onClose=${() => setName(null)} footer=${html`
        <${Button} label="Cancel" onClick=${() => setName(null)} />
        <${Button} kind="primary" label="Create" disabled=${!name.trim()} onClick=${create} />`}>
      <${Field} label="Map name"><${Input} value=${name} onInput=${setName} /></${Field}>
    </${Dialog}>`}
  `;
}
