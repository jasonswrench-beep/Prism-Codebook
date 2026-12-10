// Multiple waves in one project: each wave's file, the recipe version that cleans it, the waves side by side by
// variable, and one combined file with a wave variable.

import { useEffect, useState } from 'react';
import { call, errorText, pickSave } from './bridge';
import { Inline } from './Inline';
import { Icon } from './Icon';
import emptyWaves from './assets/illustrations/empty-waves.svg?raw';
import type { State } from './types';
import { fmt, shortDate } from './util';

interface WaveInfo {
  id: string;
  label: string;
  file: string;
  imported: string;
  active: boolean;
  recipeVersion: number | null;
  current: boolean;
  rows: number | null;
  stoppedAt: string | null;
}

interface Share {
  value: string;
  label: string | null;
  count: number;
  percent: number;
}

interface Cell {
  name: string;
  type: string;
  rows: number;
  valid: number;
  declaredMissing: number;
  systemMissing: number;
  mean?: number;
  sd?: number;
  min?: number;
  max?: number;
  shares: Share[];
}

interface Comparison {
  waves: { id: string; label: string; rows: number; variables: number }[];
  variables: { id: string; name: string; label: string; waves: (Cell | null)[]; differences: string[] }[];
}

export function WavesView(props: { state: State; onMessage: (m: string) => void }) {
  const [waves, setWaves] = useState<WaveInfo[] | null>(null);
  const [version, setVersion] = useState(0);
  const [cmp, setCmp] = useState<Comparison | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [changes, setChanges] = useState<{ id: string; list: string[] } | null>(null);
  const [notes, setNotes] = useState<{ path: string; notes: string[] } | null>(null);
  const [only, setOnly] = useState(false);
  const [find, setFind] = useState('');

  const load = async () => {
    try {
      const w = await call<{ waves: WaveInfo[]; recipeVersion: number }>('waves.list');
      setWaves(w.waves);
      setVersion(w.recipeVersion);
      setError(null);
      if (w.waves.length > 1) setCmp(await call<Comparison>('waves.compare'));
    } catch (e) {
      setError(errorText(e));
    }
  };
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.state]);

  const combine = async (path: string, confirm: boolean) => {
    try {
      const r = await call<{ needsConfirm?: boolean; notes: string[]; files?: string[]; rows?: number }>('waves.combine', { path, confirm });
      if (r.needsConfirm) {
        setNotes({ path, notes: r.notes });
        return;
      }
      setNotes(null);
      props.onMessage(`Wrote ${r.rows} rows from every wave: ${(r.files ?? []).join(', ')}`);
    } catch (e) {
      setError(errorText(e));
    }
  };

  // A variable is found by its ID, its label or its name in any wave, so a renamed variable is found by either name.
  const needle = find.trim().toLowerCase();
  const found = (v: NonNullable<typeof cmp>['variables'][number]) =>
    !needle || [v.id, v.name, v.label ?? '', ...v.waves.map((c) => c?.name ?? '')].some((t) => t.toLowerCase().includes(needle));
  const rows = cmp ? cmp.variables.filter((v) => (!only || v.differences.length > 0) && found(v)) : [];
  const differing = cmp ? cmp.variables.filter((v) => v.differences.length > 0).length : 0;
  return (
    <main className="view" aria-labelledby="wv-title">
      <div className="viewhead">
        <div>
          <h1 id="wv-title">Waves</h1>
          <p className="muted">
            Each wave is a file replayed into this project and keeps the recipe version that cleaned it, so a change made for a later wave does not change an earlier one
            until you bring it up to date. Variables are matched across waves by their IDs, whatever their names.
          </p>
        </div>
      </div>
      {error && (
        <p className="banner error" role="alert">
          <Icon name="status-error" /> {error}
        </p>
      )}
      {waves && (
        <ul className="wavecards" aria-label="Waves in this project">
          {waves.map((w) => (
            <li key={w.id} className={`wavecard ${w.active ? 'active' : ''}`}>
              <div className="with-icon wavename">
                <Icon name="tab-waves" />
                <WaveName w={w} onDone={load} onError={setError} />
              </div>
              <div className="mono small">{w.file}</div>
              <div className="muted small">
                {w.rows ?? '?'} rows, added {shortDate(w.imported)}
              </div>
              <div className="small">
                {w.stoppedAt ? (
                  <span className="warn-text with-icon">
                    <Icon name="status-warn" /> {w.stoppedAt}
                  </span>
                ) : w.active ? (
                  'Cleaned with the current recipe (the active wave)'
                ) : w.current ? (
                  `Cleaned with recipe version ${w.recipeVersion}, the current one`
                ) : (
                  <>
                    Cleaned with recipe version {w.recipeVersion}.{' '}
                    <button
                      type="button"
                      className="link"
                      onClick={async () => {
                        try {
                          const r = await call<{ changes: string[] }>('waves.changes', { id: w.id });
                          setChanges({ id: w.id, list: r.changes });
                        } catch (e) {
                          setError(errorText(e));
                        }
                      }}
                    >
                      What changed since?
                    </button>
                  </>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
      {changes && waves && (
        <section aria-labelledby="wv-ch" className="panelcard">
          <h2 id="wv-ch">
            Since {waves.find((w) => w.id === changes.id)?.label} was cleaned (recipe version {waves.find((w) => w.id === changes.id)?.recipeVersion}, now {version})
          </h2>
          {changes.list.length === 0 ? (
            <p>The recipe has not changed in a way that affects this wave.</p>
          ) : (
            <ul>
              {changes.list.map((c) => (
                <li key={c}>
                  <Inline text={c} />
                </li>
              ))}
            </ul>
          )}
          <p className="muted small">Bringing the wave up to date cleans it with the current recipe from now on. Check that each change suits this wave's file first.</p>
          <div className="row gap">
            <button
              type="button"
              onClick={async () => {
                try {
                  const r = await call<{ waves: WaveInfo[] }>('waves.update', { id: changes.id });
                  setWaves(r.waves);
                  setChanges(null);
                  await load();
                } catch (e) {
                  setError(errorText(e));
                }
              }}
            >
              Clean it with the current recipe
            </button>
            <button type="button" className="link" onClick={() => setChanges(null)}>
              Keep version {waves.find((w) => w.id === changes.id)?.recipeVersion}
            </button>
          </div>
        </section>
      )}
      {waves && waves.length < 2 && (
        <div className="empty">
          <span className="illustration" aria-hidden="true" dangerouslySetInnerHTML={{ __html: emptyWaves }} />
          <h2>One wave so far</h2>
          <p className="muted">Replay the recipe on the next wave's file (the Replay tab) to add another and compare them here.</p>
        </div>
      )}
      {cmp && (
        differing > 0 ? (
          <div className="banner warn">
            <Icon name="status-warn" />
            <div>
              <strong>{differing === 1 ? 'One variable differs' : `${differing} variables differ`} between waves.</strong>
              <p>Each difference is listed under the variable below. Comparing changes no data.</p>
            </div>
          </div>
        ) : (
          <div className="banner ok">
            <Icon name="status-ok" />
            <div>
              <strong>Every variable is defined the same way in every wave.</strong>
              <p>Comparing changes no data.</p>
            </div>
          </div>
        )
      )}
      {waves && waves.length > 1 && (
        <section className="panelcard">
          <h2>One file with every wave</h2>
          <p className="muted">The waves stacked into one canonical CSV, with a variable saying which wave each row is from, and its dictionary beside it.</p>
          {notes ? (
            <div className="scalelink">
              <p>Before writing, note:</p>
              <ul>
                {notes.notes.map((n) => (
                  <li key={n}>
                    <Inline text={n} />
                  </li>
                ))}
              </ul>
              <div className="row gap">
                <button type="button" onClick={() => combine(notes.path, true)}>
                  Write it
                </button>
                <button type="button" className="link" onClick={() => setNotes(null)}>
                  Cancel
                </button>
              </div>
            </div>
          ) : (
            <button
              type="button"
              onClick={async () => {
                const p = await pickSave('Save every wave in one file', `${props.state.name}-all-waves.csv`, ['csv'], 'CSV');
                if (p) await combine(p, false);
              }}
            >
              <Icon name="tab-export" />
              Write one file with every wave…
            </button>
          )}
        </section>
      )}
      {cmp && (
        <>
          <h2 className="with-icon">
            <Icon name="compare" />
            The waves side by side
          </h2>
          <div className="wv-tools">
            <input type="search" placeholder="Find a variable" aria-label="Find a variable by name, label or ID" value={find} onChange={(e) => setFind(e.target.value)} />
            <label>
              <input type="checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} /> Only variables that differ between waves
            </label>
          </div>
          <table className="datatable waves">
            <caption>
              {rows.length === cmp.variables.length ? `${rows.length} variables` : `${rows.length} of ${cmp.variables.length} variables`}. For each wave: valid values, declared missing and system missing; the mean and standard deviation of numbers; and the share
              of each value for variables with value labels or few values.
            </caption>
            <thead>
              <tr>
                <th scope="col">Variable</th>
                {cmp.waves.map((w) => (
                  <th scope="col" key={w.id}>
                    {w.label} ({w.rows} rows)
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((v) => (
                <tr key={v.id} className={v.differences.length ? 'flagged' : ''}>
                  <th scope="row">
                    <span className="mono">{v.name}</span> <span className="muted">{v.id}</span>
                    {v.label && <div className="muted">{v.label}</div>}
                    {v.differences.map((d) => (
                      <div key={d} className="with-icon">
                        <Icon name="status-warn" />
                        <span>
                          <Inline text={d} />
                        </span>
                      </div>
                    ))}
                  </th>
                  {v.waves.map((c, k) => (
                    <td key={k}>{c ? <CellView c={c} /> : <span className="muted">not in this wave</span>}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
          {rows.length === 0 && (
            <p className="muted" role="status">
              {needle ? `No variable${only ? ' that differs between waves' : ''} matches "${find.trim()}".` : 'No variable differs between waves.'}
            </p>
          )}
        </>
      )}
    </main>
  );
}

function CellView({ c }: { c: Cell }) {
  return (
    <>
      <div>
        {c.valid} valid, {c.declaredMissing} declared missing, {c.systemMissing} system missing
      </div>
      {c.mean !== undefined && (
        <div>
          mean {fmt(c.mean)}
          {c.sd !== undefined && `, SD ${fmt(c.sd)}`}, {fmt(c.min)} to {fmt(c.max)}
        </div>
      )}
      {c.shares.length > 0 && <div className="muted">{c.shares.map((s) => `${s.label ? `${s.value} ${s.label}` : s.value}: ${s.percent.toFixed(1)}%`).join('; ')}</div>}
    </>
  );
}

function WaveName(props: { w: WaveInfo; onDone: () => void; onError: (e: string) => void }) {
  const [editing, setEditing] = useState(false);
  const [label, setLabel] = useState(props.w.label);
  if (!editing) {
    return (
      <>
        {props.w.label}{' '}
        <button type="button" className="link small" onClick={() => setEditing(true)} aria-label={`Rename ${props.w.label}`}>
          Rename
        </button>
      </>
    );
  }
  return (
    <form
      onSubmit={async (e) => {
        e.preventDefault();
        try {
          await call('waves.label', { id: props.w.id, label });
          setEditing(false);
          props.onDone();
        } catch (err) {
          props.onError(errorText(err));
        }
      }}
    >
      <label>
        <span className="sr-only">Name of the wave</span>
        <input value={label} onChange={(e) => setLabel(e.target.value)} autoFocus />
      </label>{' '}
      <button type="submit">Save</button>{' '}
      <button type="button" className="link" onClick={() => setEditing(false)}>
        Cancel
      </button>
    </form>
  );
}
