// A shareable copy: choose what happens to each variable, see the disclosure review update as you go, and write the
// copy with its masking record. The project's data and recipe are not changed.

import { useEffect, useMemo, useState } from 'react';
import { call, errorText } from './bridge';
import { Icon } from './Icon';
import { Inline } from './Inline';
import type { State } from './types';

type Action = 'keep' | 'remove' | 'pseudonymize' | 'topCode' | 'bottomCode' | 'band' | 'round' | 'dateTo' | 'suppressRare';

interface Mask {
  var: string;
  action: Action;
  at?: number;
  width?: number;
  start?: number;
  to?: number;
  unit?: 'year' | 'month';
  min?: number;
}

interface Suggestion extends Mask {
  name: string;
  reason: string;
  quasi: boolean;
  dates: boolean;
}

interface Disclosure {
  rows: number;
  k: number;
  direct: { name: string; what: string }[];
  quasi: { id: string; name: string; why: string; distinct: number; rare: [string, number][]; rareTotal: number }[];
  classes: number;
  classesMissing: number;
  smallest: number;
  uniqueRows: number;
  rowsBelowK: number;
  openText: { name: string; rows: number; findings: string[] }[];
}

interface MaskRecordView {
  entries: { name: string; text: string; cellsChanged: number }[];
  kept: string[];
  removed: string[];
}

const ACTIONS: { id: Action; label: string; types: string[] }[] = [
  { id: 'keep', label: 'Keep', types: ['numeric', 'text', 'date'] },
  { id: 'remove', label: 'Remove', types: ['numeric', 'text', 'date'] },
  { id: 'pseudonymize', label: 'Replace with codes', types: ['numeric', 'text'] },
  { id: 'topCode', label: 'Top code', types: ['numeric'] },
  { id: 'bottomCode', label: 'Bottom code', types: ['numeric'] },
  { id: 'band', label: 'Bands', types: ['numeric'] },
  { id: 'round', label: 'Round', types: ['numeric'] },
  { id: 'dateTo', label: 'Shorten the date', types: ['date'] },
  { id: 'suppressRare', label: 'Blank rare values', types: ['numeric', 'text', 'date'] },
];

function withDefaults(m: Mask): Mask {
  switch (m.action) {
    case 'topCode':
    case 'bottomCode':
      return { var: m.var, action: m.action, at: m.at ?? 0 };
    case 'band':
      return { var: m.var, action: m.action, width: m.width ?? 10, start: m.start ?? 0 };
    case 'round':
      return { var: m.var, action: m.action, to: m.to ?? 5 };
    case 'dateTo':
      return { var: m.var, action: m.action, unit: m.unit ?? 'year' };
    case 'suppressRare':
      return { var: m.var, action: m.action, min: m.min ?? 5 };
    default:
      return { var: m.var, action: m.action };
  }
}

function plural(n: number, one: string, many: string) {
  return `${n} ${n === 1 ? one : many}`;
}

export function ShareView(props: { state: State; onMessage: (m: string) => void }) {
  const { state } = props;
  const [masks, setMasks] = useState<Record<string, Mask> | null>(null);
  const [reasons, setReasons] = useState<Record<string, string>>({});
  const [quasi, setQuasi] = useState<string[]>([]);
  // Text that holds ISO dates can be shortened like a date.
  const [dated, setDated] = useState<string[]>([]);
  const [k, setK] = useState(5);
  const [shuffle, setShuffle] = useState(false);
  const [name, setName] = useState('shareable');
  const [preview, setPreview] = useState<{ record: MaskRecordView; disclosure: Disclosure } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [written, setWritten] = useState<{ folder: string; linkFile: string | null } | null>(null);
  const [formats, setFormats] = useState<string[]>([]);
  const [losses, setLosses] = useState<Record<string, string[]> | null>(null);
  async function writeCopy(confirm: boolean) {
    setError(null);
    try {
      const r = await call<{ folder: string; linkFile: string | null; needsConfirm?: boolean; losses?: Record<string, string[]> }>('share.export', { spec, quasi, k, name, formats, confirm });
      if (r.needsConfirm) {
        setLosses(r.losses ?? {});
        return;
      }
      setLosses(null);
      setWritten(r);
      props.onMessage(`Wrote the shareable copy to ${r.folder}.`);
    } catch (e) {
      setError(errorText(e));
    }
  }

  useEffect(() => {
    call<{ suggestions: Suggestion[]; k: number }>('share.suggest', {})
      .then((r) => {
        const m: Record<string, Mask> = {};
        const why: Record<string, string> = {};
        for (const s of r.suggestions) {
          m[s.var] = withDefaults(s);
          if (s.reason) why[s.var] = s.reason;
        }
        setMasks(m);
        setReasons(why);
        setQuasi(r.suggestions.filter((s) => s.quasi).map((s) => s.var));
        setDated(r.suggestions.filter((s) => s.dates).map((s) => s.var));
        setK(r.k);
      })
      .catch((e) => setError(errorText(e)));
  }, [state.recipe.version]);

  const spec = useMemo(() => (masks ? { masks: Object.values(masks).filter((m) => m.action !== 'keep'), shuffleRows: shuffle } : null), [masks, shuffle]);

  useEffect(() => {
    if (!spec) return;
    let live = true;
    const t = window.setTimeout(() => {
      call<{ record: MaskRecordView; disclosure: Disclosure }>('share.preview', { spec, quasi, k })
        .then((p) => {
          if (live) {
            setPreview(p);
            setError(null);
          }
        })
        .catch((e) => live && setError(errorText(e)));
    }, 250);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [spec, quasi, k]);

  if (!masks) {
    return (
      <main className="view" aria-labelledby="sh-title">
        <div className="viewhead">
          <h1 id="sh-title">Shareable copy</h1>
        </div>
        {error ? <p className="banner error">{error}</p> : <p className="muted">Looking for identifiers…</p>}
      </main>
    );
  }

  const set = (id: string, m: Partial<Mask>) => setMasks({ ...masks, [id]: withDefaults({ ...masks[id], ...m }) });
  const num = (v: string) => (v.trim() === '' ? undefined : Number(v));
  const d = preview?.disclosure;

  return (
    <main className="view shareview" aria-labelledby="sh-title">
      <div className="viewhead">
        <div>
          <h1 id="sh-title">Shareable copy</h1>
          <p className="muted">Choose what happens to each variable. The copy is written to its own folder with a masking record and a disclosure review; this project's data and recipe stay as they are.</p>
        </div>
      </div>
      <div className="banner warn">
        <Icon name="status-warn" />
        <div>
          <strong>Masking reduces disclosure risk; it does not remove it.</strong>
          <p>The suggestions below are a starting point from common patterns, not a judgment that the data are safe to share. No file is sent from this application.</p>
        </div>
      </div>
      {error && (
        <p className="banner error" role="alert">
          <Icon name="status-error" />
          {error}
        </p>
      )}
      <table className="datatable">
        <caption>What happens to each variable</caption>
        <thead>
          <tr>
            <th scope="col">Variable</th>
            <th scope="col">In the copy</th>
            <th scope="col">Settings</th>
            <th scope="col">Quasi-identifier</th>
            <th scope="col">Why suggested</th>
          </tr>
        </thead>
        <tbody>
          {state.variables.map((v) => {
            const m = masks[v.id] ?? { var: v.id, action: 'keep' };
            return (
              <tr key={v.id}>
                <th scope="row">
                  <span className="mono">{v.name}</span>
                  {v.label && <div className="muted small">{v.label}</div>}
                </th>
                <td>
                  <select aria-label={`What happens to ${v.name}`} value={m.action} onChange={(e) => set(v.id, { action: e.target.value as Action })}>
                    {ACTIONS.filter((a) => a.types.includes(dated.includes(v.id) ? 'date' : v.type) || (a.id !== 'dateTo' && a.types.includes(v.type))).map((a) => (
                      <option key={a.id} value={a.id}>
                        {a.label}
                      </option>
                    ))}
                  </select>
                </td>
                <td>
                  {(m.action === 'topCode' || m.action === 'bottomCode') && (
                    <label className="inline">
                      {m.action === 'topCode' ? 'Above' : 'Below'}{' '}
                      <input className="num" inputMode="decimal" aria-label={`Cutoff for ${v.name}`} defaultValue={m.at} onChange={(e) => set(v.id, { at: num(e.target.value) })} />
                    </label>
                  )}
                  {m.action === 'band' && (
                    <>
                      <label className="inline">
                        Width <input className="num" inputMode="decimal" aria-label={`Band width for ${v.name}`} defaultValue={m.width} onChange={(e) => set(v.id, { width: num(e.target.value) })} />
                      </label>{' '}
                      <label className="inline">
                        from <input className="num" inputMode="decimal" aria-label={`First band of ${v.name} starts at`} defaultValue={m.start} onChange={(e) => set(v.id, { start: num(e.target.value) })} />
                      </label>
                    </>
                  )}
                  {m.action === 'round' && (
                    <label className="inline">
                      To the nearest <input className="num" inputMode="decimal" aria-label={`Rounding unit for ${v.name}`} defaultValue={m.to} onChange={(e) => set(v.id, { to: num(e.target.value) })} />
                    </label>
                  )}
                  {m.action === 'dateTo' && (
                    <select aria-label={`What to keep of ${v.name}`} value={m.unit} onChange={(e) => set(v.id, { unit: e.target.value as 'year' | 'month' })}>
                      <option value="year">Year</option>
                      <option value="month">Year and month</option>
                    </select>
                  )}
                  {m.action === 'suppressRare' && (
                    <label className="inline">
                      Held by fewer than <input className="num" inputMode="numeric" aria-label={`Rows needed to keep a value of ${v.name}`} defaultValue={m.min} onChange={(e) => set(v.id, { min: num(e.target.value) })} /> rows
                    </label>
                  )}
                </td>
                <td>
                  <input
                    type="checkbox"
                    aria-label={`Check ${v.name} as a quasi-identifier`}
                    checked={quasi.includes(v.id)}
                    disabled={m.action === 'remove'}
                    onChange={(e) => setQuasi(e.target.checked ? [...quasi, v.id] : quasi.filter((x) => x !== v.id))}
                  />
                </td>
                <td className="small">{reasons[v.id] ?? ''}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="row gap wrap panelcard">
        <label className="field">
          <span>Report combinations shared by fewer than</span>
          <input className="num" inputMode="numeric" value={k} onChange={(e) => setK(Math.max(2, Number(e.target.value) || 2))} />
        </label>
        <label className="check">
          <input type="checkbox" checked={shuffle} onChange={(e) => setShuffle(e.target.checked)} /> Put the rows in a new order
        </label>
      </div>

      <section className="panelcard" aria-labelledby="sh-review" aria-live="polite">
        <h2 id="sh-review">Disclosure review of the copy</h2>
        <p className="muted small">This review searches for common patterns and counts combinations of values. It does not certify that the data are de-identified.</p>
        {d && (
          <>
            <dl className="stats">
              <div className="stat">
                <dt>Direct identifiers</dt>
                <dd className={d.direct.length ? 'warn-text' : 'ok-text'}>{d.direct.length}</dd>
              </div>
              <div className="stat">
                <dt>Combinations</dt>
                <dd>{d.quasi.length ? d.classes : 'none'}</dd>
              </div>
              <div className="stat">
                <dt>Unique rows</dt>
                <dd className={d.uniqueRows ? 'warn-text' : 'ok-text'}>{d.quasi.length ? d.uniqueRows : 'none'}</dd>
              </div>
              <div className="stat">
                <dt>Rows in groups under {d.k}</dt>
                <dd className={d.rowsBelowK ? 'warn-text' : 'ok-text'}>{d.quasi.length ? d.rowsBelowK : 'none'}</dd>
              </div>
            </dl>
            <h3>Direct identifiers</h3>
            {d.direct.length === 0 ? (
              <p>None found.</p>
            ) : (
              <ul>
                {d.direct.map((x) => (
                  <li key={x.name + x.what}>
                    <span className="mono">{x.name}</span>: <Inline text={x.what} />
                  </li>
                ))}
              </ul>
            )}
            <h3>Quasi-identifiers</h3>
            {d.quasi.length === 0 ? (
              <p>None chosen.</p>
            ) : (
              <>
                <p>
                  Across {plural(d.rows, 'row', 'rows')}, {d.quasi.map((q) => q.name).join(', ')} form {plural(d.classes, 'combination', 'combinations')}. The smallest group has{' '}
                  {plural(d.smallest, 'row', 'rows')}; {plural(d.uniqueRows, 'row has', 'rows have')} a combination no other row has, and{' '}
                  {plural(d.rowsBelowK, 'row is', 'rows are')} in groups of fewer than {d.k}.
                  {d.classesMissing > 0 &&
                    ` A missing value counts as a value of its own: ${d.classesMissing} of the ${plural(d.classes, 'combination', 'combinations')} ${d.classesMissing === 1 ? 'holds' : 'hold'} at least one, so a count of complete rows only gives ${d.classes - d.classesMissing}.`}
                </p>
                <ul>
                  {d.quasi
                    .filter((q) => q.rareTotal > 0)
                    .map((q) => (
                      <li key={q.id}>
                        <span className="mono">{q.name}</span>: {plural(q.rareTotal, 'value is', 'values are')} held by fewer than {d.k} rows (
                        {q.rare.map(([v, n]) => `${v}: ${n}`).join(', ')}
                        {q.rareTotal > q.rare.length ? ', …' : ''})
                      </li>
                    ))}
                </ul>
              </>
            )}
            <h3>Open-text answers</h3>
            {d.openText.length === 0 ? (
              <p>None in the copy.</p>
            ) : (
              <ul>
                {d.openText.map((o) => (
                  <li key={o.name}>
                    <span className="mono">{o.name}</span>: {plural(o.rows, 'row', 'rows')} with text to read before sharing. <Inline text={o.findings.join(' ')} />
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </section>

      <section className="panelcard" aria-labelledby="sh-write">
        <h2 id="sh-write">Write the copy</h2>
        {preview && (
          <p>
            {plural(preview.record.removed.length, 'variable is', 'variables are')} removed and{' '}
            {plural(preview.record.entries.length - preview.record.removed.length, 'variable is', 'variables are')} masked; {preview.record.kept.length} stay as they are.
          </p>
        )}
        <div className="row gap destrow">
          <label className="field">
            <span>Name of the copy</span>
            <input value={name} onChange={(e) => setName(e.target.value)} />
          </label>
          <button
            type="button"
            className="primary"
            disabled={!preview || !name.trim()}
            onClick={() => writeCopy(false)}
          >
            <Icon name="tab-share" />
            Save the shareable copy
          </button>
        </div>
        <fieldset className="row gap wrap">
          <legend>Also as (the CSV and its dictionary are always written)</legend>
          {[
            ['spss', 'SPSS (.sav)'],
            ['xlsx', 'Excel (.xlsx)'],
            ['stata', 'Stata (.dta)'],
            ['rds', 'R (.rds)'],
          ].map(([f, label]) => (
            <label key={f} className="row gap">
              <input type="checkbox" checked={formats.includes(f)} onChange={() => { setLosses(null); setFormats(formats.includes(f) ? formats.filter((x) => x !== f) : [...formats, f]); }} />
              {label}
            </label>
          ))}
        </fieldset>
        {losses && (
          <div className="banner warn" role="alert">
            <div>
            <p>These formats cannot hold everything in the copy:</p>
            <ul>
              {Object.entries(losses).flatMap(([f, ws]) => ws.map((w) => <li key={f + w}>{({ xlsx: 'Excel', spss: 'SPSS', stata: 'Stata', rds: 'R' } as Record<string, string>)[f] ?? f}: {w}</li>))}
            </ul>
            <div className="row gap">
              <button type="button" className="primary" onClick={() => writeCopy(true)}>
                Write it anyway
              </button>
              <button type="button" onClick={() => setLosses(null)}>
                Cancel
              </button>
            </div>
            </div>
          </div>
        )}
        {written && (
          <div className="banner ok">
            <Icon name="status-ok" />
            <p>
            Written to <span className="mono">{written.folder}</span>: the data, its dictionary, the masking record and the disclosure review.
            {written.linkFile && (
              <>
                {' '}
                The list linking codes back to the original identifiers is in <span className="mono">{written.linkFile}</span>. Keep it private: it is not part of the copy.
              </>
            )}
            </p>
          </div>
        )}
      </section>
    </main>
  );
}
