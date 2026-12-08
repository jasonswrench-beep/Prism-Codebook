// Prism Codebook: the start screen, the import flow and the project workspace (Data, Recipe, Profile, Waves, Export,
// Share, and Replay while one is in progress).

import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { call, errorText, pickFile, pickFolder, pickSave } from './bridge';
import { Inline } from './Inline';
import { DataView } from './DataView';
import { ImportView, baseName } from './ImportView';
import { ProfileView } from './ProfileView';
import { RecipeView } from './RecipeView';
import { ReplayView } from './ReplayView';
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
    ...(replay ? [{ id: 'replay' as Tab, label: 'Replay', icon: 'tab-replay' as IconName }] : []),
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
        {tab === 'replay' && replay && (
          <ReplayView
            replay={replay}
            state={state}
            onReplay={(r) => {
              setReplay(r);
              if (!r) setTab('data');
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

function ExportView(props: { state: State; onState: (s: State) => void; onMessage: (m: string) => void; onError: (e: string | null) => void }) {
  const [confirm, setConfirm] = useState<{ what: string; losses: string[]; go: () => Promise<void> } | null>(null);
  const stem = props.state.name.replace(/[^\w.-]+/g, '-');

  async function save(cmd: string, ext: string, label: string, extra: Record<string, unknown> = {}) {
    props.onError(null);
    const path = await pickSave(`Save ${label}`, `${stem}.${ext}`, [ext], label);
    if (!path) return;
    try {
      const r = await call<{ files?: string[]; needsConfirm?: boolean; losses?: string[]; warnings?: string[] }>(cmd, { path, ...extra });
      if (r.needsConfirm) {
        setConfirm({
          what: label,
          losses: r.losses ?? [],
          go: async () => {
            const r2 = await call<{ files: string[] }>(cmd, { path, ...extra, confirm: true });
            props.onMessage(`Wrote ${r2.files.map(baseName).join(' and ')}.`);
          },
        });
        return;
      }
      props.onMessage(`Wrote ${(r.files ?? []).map(baseName).join(' and ')}.${(r.warnings ?? []).map((w) => ' ' + w).join('')}`);
    } catch (e) {
      props.onError(errorText(e));
    }
  }

  return (
    <main className="pad exportview" aria-labelledby="ex-title">
      <h1 id="ex-title">Export</h1>
      <p>Every output comes from the stored source and recipe version {props.state.recipe.version}; the source is never changed.</p>
      <section className="cards">
        <div className="card">
          <h2>Clean dataset</h2>
          <p>CSV in the canonical form (UTF-8, line feeds, exact numbers, ISO dates, blank for system missing), with a sidecar dictionary that says which codes are missing. The same source and recipe always give the same bytes.</p>
          <div className="row gap wrap">
            <button type="button" className="primary" onClick={() => save('export.csv', 'csv', 'Clean dataset (CSV)')}>
              CSV and dictionary
            </button>
            <button type="button" onClick={() => save('export.spss', 'sav', 'SPSS data file')}>
              SPSS (.sav)
            </button>
            <button type="button" onClick={() => save('export.stata', 'dta', 'Stata data file')}>
              Stata (.dta)
            </button>
            <button type="button" onClick={() => save('export.xlsx', 'xlsx', 'Excel workbook')}>
              Excel (.xlsx)
            </button>
          </div>
        </div>
        <div className="card">
          <h2>Portable dictionary</h2>
          <p>Every variable's ID, original name, name, label, type, level, value labels, missing declarations, scale membership, notes and a plain-language explanation.</p>
          <div className="row gap wrap">
            <button type="button" onClick={() => save('export.dictionary', 'json', 'Dictionary (JSON)', { format: 'json' })}>
              JSON
            </button>
            <button type="button" onClick={() => save('export.dictionary', 'csv', 'Dictionary table (CSV)', { format: 'csv' })}>
              Table (CSV)
            </button>
            <button type="button" onClick={() => save('export.dictionary', 'html', 'Dictionary (HTML)', { format: 'html' })}>
              Readable page (HTML)
            </button>
          </div>
        </div>
        <div className="card">
          <h2>Cleaning report</h2>
          <p>Every step in order, with settings, counts, notes and dates, ready for a methods appendix.</p>
          <div className="row gap wrap">
            <button type="button" onClick={() => save('export.report', 'html', 'Cleaning report (HTML)', { format: 'html' })}>
              HTML
            </button>
            <button type="button" onClick={() => save('export.report', 'md', 'Cleaning report (Markdown)', { format: 'md' })}>
              Markdown
            </button>
          </div>
        </div>
        <div className="card">
          <h2>Codebook</h2>
          <p>One entry per variable with its response options and counts, missing codes, how it was made or scored, and summary statistics. Every version has real headings and table headers for screen readers; the PDF is tagged, with bookmarks and a linked list of variables.</p>
          <div className="row gap">
            <button type="button" onClick={() => save('export.codebook', 'html', 'Codebook (web page)', { format: 'html' })}>
              Web page
            </button>
            <button type="button" onClick={() => save('export.codebook', 'docx', 'Codebook (Word)', { format: 'docx' })}>
              Word
            </button>
            <button type="button" onClick={() => save('export.codebook', 'pdf', 'Codebook (PDF)', { format: 'pdf' })}>
              PDF
            </button>
          </div>
          <PdfFontPicker state={props.state} onState={props.onState} onError={props.onError} />
        </div>
        <div className="card">
          <h2>Recipe</h2>
          <p>The replayable file: each step, its settings and the schema it expects. Load it with "Replay a recipe on a new file".</p>
          <p>The same steps as an R script, to reproduce the cleaning outside Prism Codebook. Keep it beside the source file.</p>
          <div className="row gap">
            <button type="button" onClick={() => save('recipe.export', 'json', 'Recipe')}>
              Save the recipe
            </button>
            <button type="button" onClick={() => save('export.r', 'R', 'R script')}>
              R code
            </button>
          </div>
        </div>
        <div className="card">
          <h2>Everything</h2>
          <p>Writes the CSV, its dictionary, the dictionary table and page, the codebook, the report, the recipe and its R script into the project's exports folder.</p>
          <button
            type="button"
            onClick={async () => {
              try {
                const r = await call<{ files: string[]; warnings?: string[] }>('export.all');
                props.onMessage(`Wrote ${r.files.length} files to the exports folder.${(r.warnings ?? []).map((w) => ' ' + w).join('')}`);
              } catch (e) {
                props.onError(errorText(e));
              }
            }}
          >
            Export all
          </button>
        </div>
      </section>
      {confirm && (
        <div className="modal-back">
          <div className="modal" role="alertdialog" aria-modal="true" aria-labelledby="lose-title" aria-describedby="lose-list">
            <h2 id="lose-title">Before writing the {confirm.what}</h2>
            <p>This format cannot hold everything in the project. This is what will be lost or changed:</p>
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
              <button type="button" onClick={() => setConfirm(null)}>
                Cancel
              </button>
            </div>
          </div>
        </div>
      )}
    </main>
  );
}
