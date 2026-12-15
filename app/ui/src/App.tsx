// Prism Codebook: the start screen, the import flow and the project workspace (Data, Recipe, Profile, Waves, Export,
// Share, and Replay while one is in progress).

import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { call, errorText, pickFile, pickFolder } from './bridge';
import { Inline } from './Inline';
import { DataView } from './DataView';
import { ImportView, baseName } from './ImportView';
import { ProfileView } from './ProfileView';
import { RecipeView } from './RecipeView';
import { ReplayStart, ReplayView } from './ReplayView';
import { ShareView } from './ShareView';
import { WavesView } from './WavesView';
import type { ImportPreview, ReplayState, State } from './types';
import icon from './assets/icon.svg';
import { Icon } from './Icon';
import type { IconName } from './Icon';

type Tab = 'data' | 'recipe' | 'profile' | 'waves' | 'export' | 'share' | 'replay';
const DATA_EXT = ['csv', 'txt', 'tsv', 'xlsx', 'xls', 'xlsm', 'ods', 'sav', 'zsav', 'dta'];

export function App() {
  const [state, setState] = useState<State | null>(null);
  const [importing, setImporting] = useState<ImportPreview | null>(null);
  const [replay, setReplay] = useState<ReplayState | null>(null);
  const [tab, setTab] = useState<Tab>('data');
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    call<State>('project.state').then((s) => s.open && setState(s)).catch(() => {});
  }, []);

  const onState = (s: State, m?: string) => {
    setState(s);
    setMessage(m ?? null);
    setError(null);
  };

  async function run<T>(f: () => Promise<T>): Promise<T | undefined> {
    setError(null);
    setBusy(true);
    try {
      return await f();
    } catch (e) {
      setError(errorText(e));
      return undefined;
    } finally {
      setBusy(false);
    }
  }

  async function newProject() {
    const path = await pickFile('Choose a data file', DATA_EXT, 'Data files');
    if (!path) return;
    const p = await run(() => call<ImportPreview>('import.preview', { path }));
    if (p) setImporting(p);
  }

  async function openProject() {
    const folder = await pickFolder('Open a Prism Codebook project folder');
    if (!folder) return;
    const s = await run(() => call<State>('project.open', { folder }));
    if (s) {
      onState(s, `Opened ${s.name}.`);
      setTab('data');
    }
  }

  async function replayNew(withRecipe: boolean) {
    let recipePath: string | null = null;
    if (withRecipe) {
      recipePath = await pickFile('Choose a recipe', ['json'], 'Prism Codebook recipe');
      if (!recipePath) return;
    }
    const path = await pickFile('Choose the new data file', DATA_EXT, 'Data files');
    if (!path) return;
    const r = await run(() => call<ReplayState>('replay.start', recipePath ? { path, recipePath } : { path }));
    if (r) {
      setReplay(r);
      setTab('replay');
    }
  }

  async function undo(cmd: 'recipe.undo' | 'recipe.redo') {
    const r = await run(() => call<{ summary: string; state: State }>(cmd));
    if (r) onState(r.state, r.summary);
  }

  // Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z), except while typing, where they act on the text.
  const keys = useRef<(e: KeyboardEvent) => void>(() => {});
  keys.current = (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey || !state?.open || importing || busy) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest('textarea, select, [contenteditable], input:not([type=checkbox]):not([type=radio])')) return;
    const k = e.key.toLowerCase();
    const cmd = k === 'y' || (k === 'z' && e.shiftKey) ? 'recipe.redo' : k === 'z' ? 'recipe.undo' : null;
    if (!cmd) return;
    e.preventDefault();
    if (cmd === 'recipe.undo' ? state.recipe.undo : state.recipe.redo) void undo(cmd);
  };
  useEffect(() => {
    const f = (e: KeyboardEvent) => keys.current(e);
    window.addEventListener('keydown', f);
    return () => window.removeEventListener('keydown', f);
  }, []);

  if (importing)
    return (
      <Shell busy={busy} error={error} message={message}>
        <ImportView
          initial={importing}
          onCancel={() => setImporting(null)}
          onCreated={(s) => {
            setImporting(null);
            onState(s, `Created ${s.name}. The source file is stored read-only in the project.`);
            setTab('data');
          }}
        />
      </Shell>
    );

  if (!state?.open)
    return (
      <Shell busy={busy} error={error} message={message}>
        {replay ? (
          <ReplayView replay={replay} state={null} onReplay={setReplay} onState={(s, m) => onState(s, m)} />
        ) : (
          <main className="start" aria-labelledby="start-title">
            <img src={icon} alt="" width={96} height={96} />
            <h1 id="start-title">Prism Codebook</h1>
            <p className="lead">Explain how each raw survey response became a value in your analysis, and rerun the same decisions on the next wave of data.</p>
            <div className="start-actions">
              <button type="button" className="start-card" onClick={newProject}>
                <Icon name="project-new" size={24} />
                <strong>New project from a data file</strong>
                <span className="muted">Import CSV, Excel, SPSS or Stata. The original file is kept unchanged.</span>
              </button>
              <button type="button" className="start-card" onClick={openProject}>
                <Icon name="project-open" size={24} />
                <strong>Open a project</strong>
                <span className="muted">Continue with its data, dictionary and recipe.</span>
              </button>
              <button type="button" className="start-card" onClick={() => replayNew(true)}>
                <Icon name="tab-replay" size={24} />
                <strong>Replay a recipe on a new file</strong>
                <span className="muted">Use the same steps on the next wave of data.</span>
              </button>
            </div>
            <p className="local with-icon">
              <Icon name="source-locked" />
              Everything stays on this computer.
            </p>
          </main>
        )}
      </Shell>
    );

  const tabs: { id: Tab; label: string; icon: IconName }[] = [
    { id: 'data', label: 'Data', icon: 'tab-data' },
    { id: 'recipe', label: `Recipe (${state.recipe.steps.length})`, icon: 'tab-recipe' },
    { id: 'profile', label: 'Profile', icon: 'tab-profile' },
    { id: 'waves', label: `Waves (${state.sources.length})`, icon: 'tab-waves' },
    { id: 'export', label: 'Export', icon: 'tab-export' },
    { id: 'share', label: 'Share', icon: 'tab-share' },
    { id: 'replay', label: 'Replay', icon: 'tab-replay' },
  ];

  return (
    <Shell busy={busy} error={error} message={message} onDismiss={() => setMessage(null)}>
      <header className="topbar">
        <img src={icon} alt="" width={32} height={32} />
        <div className="title">
          <strong>{state.name}</strong>
          <span className="muted small">
            {baseName(state.source.file)}, {state.rows <= state.sourceRows ? `${state.rows} of ${state.sourceRows} rows` : `${state.rows} rows (${state.sourceRows} in the file)`}, {state.variables.length} variables, recipe version {state.recipe.version}
          </span>
        </div>
        <span className="preserved with-icon small">
          <Icon name="source-locked" />
          Original preserved
        </span>
        <div className="row gap">
          <ThemeSwitch />
          <button type="button" onClick={() => undo('recipe.undo')} disabled={busy || !state.recipe.undo} title={state.recipe.undo ? `Undo: ${state.recipe.undo}` : 'Nothing to undo'}>
            <Icon name="undo" />
            Undo
          </button>
          <button type="button" onClick={() => undo('recipe.redo')} disabled={busy || !state.recipe.redo} title={state.recipe.redo ? `Redo: ${state.recipe.redo}` : 'Nothing to redo'}>
            <Icon name="redo" />
            Redo
          </button>
          <button type="button" onClick={() => replayNew(false)} disabled={busy}>
            <Icon name="tab-replay" />
            Replay on a new wave
          </button>
          <button type="button" onClick={openProject} disabled={busy}>
            <Icon name="project-open" />
            Open
          </button>
          <button type="button" onClick={newProject} disabled={busy}>
            <Icon name="project-new" />
            New
          </button>
        </div>
      </header>
      <Tabs tabs={tabs} tab={tab} onTab={setTab} />
      <div className="tabpanel" role="tabpanel" id={`panel-${tab}`} aria-labelledby={`tab-${tab}`}>
        {tab === 'data' && <DataView state={state} onState={onState} />}
        {tab === 'recipe' && <RecipeView state={state} onState={onState} />}
        {tab === 'profile' && <ProfileView state={state} />}
        {tab === 'waves' && <WavesView state={state} onMessage={setMessage} />}
        {tab === 'export' && <ExportView state={state} onState={setState} onMessage={setMessage} onError={setError} />}
        {tab === 'share' && <ShareView state={state} onMessage={setMessage} />}
        {tab === 'replay' && !replay && <ReplayStart state={state} busy={busy} onStart={replayNew} />}
        {tab === 'replay' && replay && (
          <ReplayView
            replay={replay}
            state={state}
            onReplay={(r) => {
              setReplay(r);
            }}
            onState={onState}
          />
        )}
      </div>
    </Shell>
  );
}

function Tabs(props: { tabs: { id: Tab; label: string; icon: IconName }[]; tab: Tab; onTab: (t: Tab) => void }) {
  const refs = useRef<Record<string, HTMLButtonElement | null>>({});
  return (
    <div role="tablist" aria-label="Views" className="tabs">
      {props.tabs.map((t, i) => (
        <button
          key={t.id}
          id={`tab-${t.id}`}
          role="tab"
          ref={(el) => {
            refs.current[t.id] = el;
          }}
          aria-selected={props.tab === t.id}
          aria-controls={`panel-${t.id}`}
          tabIndex={props.tab === t.id ? 0 : -1}
          onClick={() => props.onTab(t.id)}
          onKeyDown={(e) => {
            const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
            if (!d) return;
            const n = props.tabs[(i + d + props.tabs.length) % props.tabs.length];
            props.onTab(n.id);
            refs.current[n.id]?.focus();
          }}
        >
          <Icon name={t.icon} />
          {t.label}
        </button>
      ))}
    </div>
  );
}

function Shell(props: { children: ReactNode; busy: boolean; error: string | null; message: string | null; onDismiss?: () => void }) {
  return (
    <div className="shell" aria-busy={props.busy}>
      {props.children}
      <div className="toasts" aria-live="polite">
        {props.error && (
          <p className="toast error" role="alert">
            <Icon name="status-error" />{' '}
            {props.error}
          </p>
        )}
        {props.message && (
          <p className="toast">
            <Inline text={props.message} />{' '}
            {props.onDismiss && (
              <button type="button" className="link" onClick={props.onDismiss}>
                Dismiss
              </button>
            )}
          </p>
        )}
      </div>
    </div>
  );
}

interface FontFamily {
  family: string;
  monospaced: boolean;
  hasBold: boolean;
  problem?: string | null;
}

/** The font of the PDF codebook: the standard fonts, or a family installed on this computer, embedded. */
function PdfFontPicker(props: { state: State; onState: (s: State) => void; onError: (e: string | null) => void }) {
  const [families, setFamilies] = useState<FontFamily[] | null>(null);
  const current = props.state.pdfFont;
  async function choose(family: string, mono: string) {
    props.onError(null);
    try {
      props.onState(await call<State>('codebook.setFont', family ? { family, mono: mono || undefined } : {}));
    } catch (e) {
      props.onError(errorText(e));
    }
  }
  if (!families)
    return (
      <p>
        PDF font: {current ? current.family + (current.mono ? `, code in ${current.mono}` : '') : 'the standard fonts'}.{' '}
        <button type="button" className="link" onClick={() => call<FontFamily[]>('fonts.list').then(setFamilies, (e) => props.onError(errorText(e)))}>
          Choose a font from this computer
        </button>
      </p>
    );
  const usable = families.filter((f) => !f.problem);
  return (
    <div className="row gap wrap">
      <label className="field">
        <span>PDF font</span>
        <select value={current?.family ?? ''} onChange={(e) => choose(e.target.value, current?.mono ?? '')}>
          <option value="">Standard fonts (not embedded)</option>
          {usable.map((f) => (
            <option key={f.family} value={f.family}>
              {f.family}
              {f.hasBold ? '' : ' (no bold style)'}
            </option>
          ))}
        </select>
        <small className="muted">
          A font from this computer is embedded in the PDF, so more characters show and the file meets PDF/UA. {families.length - usable.length} installed{' '}
          {families.length - usable.length === 1 ? 'family does' : 'families do'} not allow embedding or cannot be used and are not listed.
        </small>
      </label>
      {current && (
        <label className="field">
          <span>Font for variable names (optional)</span>
          <select value={current.mono ?? ''} onChange={(e) => choose(current.family, e.target.value)}>
            <option value="">The same font</option>
            {usable
              .filter((f) => f.monospaced)
              .map((f) => (
                <option key={f.family} value={f.family}>
                  {f.family}
                </option>
              ))}
          </select>
        </label>
      )}
    </div>
  );
}

interface ExportItem {
  key: string;
  label: string;
  cmd: string;
  file: (stem: string) => string;
  extra?: Record<string, unknown>;
}

const EXPORT_GROUPS: { title: string; hint: string; items: ExportItem[] }[] = [
  {
    title: 'Data files',
    hint: 'The cleaned data. The CSV is the canonical form (UTF-8, exact numbers, ISO dates, blank for system missing) with a dictionary beside it, and the same source and recipe always give the same bytes.',
    items: [
      { key: 'csv', label: 'CSV and its dictionary (.csv)', cmd: 'export.csv', file: (s) => `${s}.csv` },
      { key: 'xlsx', label: 'Excel (.xlsx)', cmd: 'export.xlsx', file: (s) => `${s}.xlsx` },
      { key: 'sav', label: 'SPSS (.sav)', cmd: 'export.spss', file: (s) => `${s}.sav` },
      { key: 'dta', label: 'Stata (.dta)', cmd: 'export.stata', file: (s) => `${s}.dta` },
      { key: 'rds', label: 'R data (.rds)', cmd: 'export.rds', file: (s) => `${s}.rds` },
    ],
  },
  {
    title: 'Documentation',
    hint: 'The dictionary lists every variable with its labels, missing values and how it was made. The codebook adds counts and statistics; the PDF is tagged, with bookmarks and a linked list of variables. The report lists every step for a methods appendix.',
    items: [
      { key: 'dict-csv', label: 'Data dictionary table (.csv)', cmd: 'export.dictionary', file: (s) => `${s}-dictionary.csv`, extra: { format: 'csv' } },
      { key: 'dict-json', label: 'Data dictionary (.json)', cmd: 'export.dictionary', file: (s) => `${s}-dictionary.json`, extra: { format: 'json' } },
      { key: 'dict-html', label: 'Data dictionary page (.html)', cmd: 'export.dictionary', file: (s) => `${s}-dictionary.html`, extra: { format: 'html' } },
      { key: 'cb-pdf', label: 'Codebook (.pdf)', cmd: 'export.codebook', file: (s) => `${s}-codebook.pdf`, extra: { format: 'pdf' } },
      { key: 'cb-docx', label: 'Codebook (.docx)', cmd: 'export.codebook', file: (s) => `${s}-codebook.docx`, extra: { format: 'docx' } },
      { key: 'cb-html', label: 'Codebook page (.html)', cmd: 'export.codebook', file: (s) => `${s}-codebook.html`, extra: { format: 'html' } },
      { key: 'rep-html', label: 'Cleaning report (.html)', cmd: 'export.report', file: (s) => `${s}-cleaning-report.html`, extra: { format: 'html' } },
      { key: 'rep-md', label: 'Cleaning report (.md)', cmd: 'export.report', file: (s) => `${s}-cleaning-report.md`, extra: { format: 'md' } },
    ],
  },
  {
    title: 'Reproducibility',
    hint: 'The recipe replays every step on the next wave ("Replay a recipe on a new file"). The R script repeats the cleaning outside Prism Codebook; keep it beside the source file.',
    items: [
      { key: 'recipe', label: 'Recipe (.json)', cmd: 'recipe.export', file: (s) => `${s}-recipe.json` },
      { key: 'r', label: 'R script (.R)', cmd: 'export.r', file: (s) => `${s}.R` },
    ],
  },
];

function ExportView(props: { state: State; onState: (s: State) => void; onMessage: (m: string) => void; onError: (e: string | null) => void }) {
  const [confirm, setConfirm] = useState<{ what: string; losses: string[]; go: () => Promise<void>; cancel: () => void } | null>(null);
  // The ticked files are remembered for each project folder, so they stay as they were left.
  const chosenKey = `prismcodebook.export.${props.state.folder}`;
  const [chosen, setChosenState] = useState<string[]>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(chosenKey) ?? 'null');
      const known = new Set(EXPORT_GROUPS.flatMap((g) => g.items.map((i) => i.key)));
      if (Array.isArray(saved)) return saved.filter((k): k is string => typeof k === 'string' && known.has(k));
    } catch {
      // A damaged entry falls back to the usual choice.
    }
    return ['csv', 'dict-csv', 'cb-pdf', 'recipe'];
  });
  const setChosen = (next: string[]) => {
    setChosenState(next);
    try {
      localStorage.setItem(chosenKey, JSON.stringify(next));
    } catch {
      // Without storage the choice simply isn't remembered.
    }
  };
  const sep = props.state.folder.includes('\\') ? '\\' : '/';
  const [folder, setFolder] = useState(`${props.state.folder}${sep}exports`);
  const [busy, setBusy] = useState(false);
  const stem = props.state.name.replace(/\.[A-Za-z0-9]{1,5}$/, '').replace(/[^\w.-]+/g, '-') || 'export';
  const all = EXPORT_GROUPS.flatMap((g) => g.items);
  const picked = all.filter((i) => chosen.includes(i.key));
  const toggle = (k: string) => setChosen(chosen.includes(k) ? chosen.filter((x) => x !== k) : [...chosen, k]);

  async function exportSelected() {
    props.onError(null);
    props.onMessage('');
    setBusy(true);
    const written: string[] = [];
    const warnings: string[] = [];
    const held: { item: ExportItem; path: string; losses: string[] }[] = [];
    try {
      for (const item of picked) {
        const path = `${folder}${sep}${item.file(stem)}`;
        const r = await call<{ files?: string[]; needsConfirm?: boolean; losses?: string[]; warnings?: string[] }>(item.cmd, { path, ...item.extra });
        if (r.needsConfirm) held.push({ item, path, losses: r.losses ?? [] });
        else {
          written.push(...(r.files ?? [path]));
          warnings.push(...(r.warnings ?? []));
        }
      }
    } catch (e) {
      props.onError(errorText(e));
    } finally {
      setBusy(false);
    }
    // One message for the whole export: when a format needs the loss question, it waits for the answer.
    const report = (files: string[], notWritten: string[]) => {
      const parts: string[] = [];
      if (files.length) parts.push(`Wrote ${[...new Set(files.map(baseName))].join(', ')}.`);
      if (notWritten.length) parts.push(`${notWritten.join(' and ')}: not written.`);
      parts.push(...warnings);
      if (parts.length) props.onMessage(parts.join(' '));
    };
    if (!held.length) {
      report(written, []);
      return;
    }
    const what = held.map((h) => h.item.label).join(' and ');
    setConfirm({
      what,
      losses: held.flatMap((h) => h.losses.map((l) => `${h.item.label}: ${l}`)),
      go: async () => {
        const files = [...written];
        try {
          for (const h of held) files.push(...((await call<{ files: string[] }>(h.item.cmd, { path: h.path, ...h.item.extra, confirm: true })).files ?? []));
        } finally {
          report(files, []);
        }
      },
      cancel: () => report(written, [what]),
    });
  }

  return (
    <main className="view exportview" aria-labelledby="ex-title">
      <div className="viewhead">
        <div>
          <h1 id="ex-title">Export</h1>
          <p className="muted">Create files from the stored source and recipe version {props.state.recipe.version}. The source file is never changed.</p>
        </div>
      </div>
      {EXPORT_GROUPS.map((g) => (
        <fieldset key={g.title} className="card-fieldset">
          <legend>{g.title}</legend>
          <p className="muted small">{g.hint}</p>
          <div className="checkgrid">
            {g.items.map((i) => (
              <label key={i.key} className="check">
                <input type="checkbox" checked={chosen.includes(i.key)} onChange={() => toggle(i.key)} />
                {i.label}
              </label>
            ))}
          </div>
          {g.title === 'Documentation' && <PdfFontPicker state={props.state} onState={props.onState} onError={props.onError} />}
        </fieldset>
      ))}
      <fieldset className="card-fieldset">
        <legend>Destination</legend>
        <div className="row gap destrow">
        <label className="field grow">
          <span>Folder</span>
          <input value={folder} onChange={(e) => setFolder(e.target.value)} />
        </label>
        <button type="button" onClick={async () => setFolder((await pickFolder('Choose the folder for the exported files', folder)) ?? folder)}>
          <Icon name="project-open" />
          Choose folder
        </button>
        </div>
        <p className="muted small">Files are named after the project ({stem}). A file of the same name in that folder is replaced.</p>
      </fieldset>
      {picked.length > 0 ? (
        <div className="banner ok">
          <Icon name="status-ok" />
          <div>
            <strong>Ready to export {picked.length === 1 ? 'one file' : `${picked.length} files`}.</strong>
            <p>
              {props.state.rows} rows, {props.state.variables.length} variables, recipe version {props.state.recipe.version}. Declared missing codes stay documented in every format that can hold them;
              you are asked first where a format cannot. Notes, variable IDs and explanations are in the dictionary written beside SPSS, Stata and R files.
            </p>
          </div>
        </div>
      ) : (
        <p className="muted">Choose at least one file.</p>
      )}
      <div className="row gap between">
        <div className="row gap">
          <button type="button" className="link" onClick={() => setChosen(all.map((i) => i.key))}>
            Choose all
          </button>
          <button type="button" className="link" onClick={() => setChosen([])}>
            Clear
          </button>
        </div>
        <button type="button" className="primary" disabled={busy || picked.length === 0 || !folder} onClick={exportSelected}>
          <Icon name="tab-export" />
          Export selected
        </button>
      </div>
      {confirm && (
        <div className="modal-back">
          <div className="modal" role="alertdialog" aria-modal="true" aria-labelledby="lose-title" aria-describedby="lose-list">
            <h2 id="lose-title">Before writing the {confirm.what}</h2>
            <p>{confirm.what.includes(' and ') ? 'These formats cannot' : 'This format cannot'} hold everything in the project. This is what will be lost or changed:</p>
            <ul id="lose-list">
              {confirm.losses.map((l) => (
                <li key={l}>{l}</li>
              ))}
            </ul>
            <div className="row gap">
              <button
                type="button"
                className="primary"
                autoFocus
                onClick={async () => {
                  const c = confirm;
                  setConfirm(null);
                  try {
                    await c.go();
                  } catch (e) {
                    props.onError(errorText(e));
                  }
                }}
              >
                Write it anyway
              </button>
              <button
                type="button"
                onClick={() => {
                  confirm.cancel();
                  setConfirm(null);
                }}
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}
    </main>
  );
}

// Light is the default. The choice of dark is kept on this computer for the next start.
function ThemeSwitch() {
  const [dark, setDark] = useState(document.documentElement.dataset.theme === 'dark');
  function toggle() {
    const next = !dark;
    setDark(next);
    if (next) document.documentElement.dataset.theme = 'dark';
    else delete document.documentElement.dataset.theme;
    localStorage.setItem('prismcodebook.theme', next ? 'dark' : 'light');
  }
  return (
    <button type="button" aria-pressed={dark} onClick={toggle}>
      Dark mode
    </button>
  );
}
