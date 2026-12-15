// The main screen: the variable list on the left, the step builder above the data grid in the center, and the selected
// variable's dictionary entry and profile on the right.

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import { call, errorText } from './bridge';
import { Inline } from './Inline';
import { StepBuilder } from './StepBuilder';
import { Icon } from './Icon';
import type { Cell, Page, State, VarProfile, Variable } from './types';
import { fmt, pairsText } from './util';

const ROW_H = 28;
const PAGE = 200;

export function DataView(props: { state: State; onState: (s: State, message?: string) => void }) {
  const { state } = props;
  const [current, setCurrent] = useState<string | null>(state.variables[0]?.id ?? null);
  const [checked, setChecked] = useState<string[]>([]);
  const [filter, setFilter] = useState('');
  const [showBuilder, setShowBuilder] = useState(true);
  const shown = state.variables.filter((v) => (v.name + ' ' + v.label).toLowerCase().includes(filter.toLowerCase()));
  const currentVar = state.variables.find((v) => v.id === current) ?? null;

  return (
    <div className="dataview">
      <nav className="varlist" aria-label="Variables">
        <div className="pad">
          <input type="search" placeholder="Filter variables" aria-label="Filter variables" value={filter} onChange={(e) => setFilter(e.target.value)} />
          <p className="muted small">
            {state.variables.length} variables. Tick variables to use them in the next step.
          </p>
        </div>
        <ul role="listbox" aria-label="Variables" aria-multiselectable="false">
          {shown.map((v) => (
            <li key={v.id} role="option" aria-selected={v.id === current} className={v.id === current ? 'sel' : ''}>
              <input type="checkbox" aria-label={`Use ${v.name} in the next step`} checked={checked.includes(v.id)} onChange={() => setChecked(checked.includes(v.id) ? checked.filter((x) => x !== v.id) : [...checked, v.id])} />
              <button type="button" className="varbtn" onClick={() => setCurrent(v.id)}>
                <span className="mono">{v.name}</span>
                <span className={`typeicon t-${v.type}`} title={v.type === 'numeric' ? 'Number' : v.type === 'date' ? 'Date' : 'Text'}>
                  <Icon name={v.type === 'numeric' ? 'type-number' : v.type === 'date' ? 'type-date' : 'type-text'} />
                  <span className="sr-only">{v.type === 'numeric' ? 'number' : v.type === 'date' ? 'date' : 'text'}</span>
                </span>
                {v.origin.kind === 'derived' && <span className="tag">new</span>}
                {v.role === 'identifier' && <span className="tag">ID</span>}
              </button>
            </li>
          ))}
        </ul>
      </nav>
      <main className="center">
        <div className="row gap pad-x">
          <button type="button" className="link" aria-expanded={showBuilder} onClick={() => setShowBuilder(!showBuilder)}>
            {showBuilder ? 'Hide the step builder' : 'Show the step builder'}
          </button>
        </div>
        {showBuilder && <StepBuilder state={state} selected={checked.length ? checked : current ? [current] : []} onApplied={(s, m) => props.onState(s, m)} />}
        <Grid state={state} current={current} onCurrent={setCurrent} />
      </main>
      <aside className="varpanel" aria-label="Selected variable">
        {currentVar ? <VarPanel v={currentVar} state={state} /> : <p className="pad muted">Choose a variable.</p>}
      </aside>
    </div>
  );
}

function cellView(c: Cell): { text: string; cls: string; title?: string } {
  if (c === null) return { text: '', cls: 'sys', title: 'System missing' };
  if (typeof c === 'string') return { text: c, cls: '' };
  if (c.k === 'd') return { text: c.v, cls: 'decl', title: 'Declared missing' };
  return { text: '', cls: 'sys', title: `System missing${c.r ? `: ${c.r}` : ''}` };
}

function Grid(props: { state: State; current: string | null; onCurrent: (id: string) => void }) {
  const { state } = props;
  const total = state.rows;
  const cols = state.variables;
  const box = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState(0);
  const [height, setHeight] = useState(400);
  const [pages, setPages] = useState<Map<number, Page>>(new Map());
  const [active, setActive] = useState<[number, number]>([0, 0]);
  const loading = useRef<Set<number>>(new Set());
  const [error, setError] = useState<string | null>(null);

  // A new state (a step applied, a replay accepted) means new data.
  useEffect(() => {
    setPages(new Map());
    loading.current = new Set();
  }, [state]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const first = Math.max(0, Math.floor(scroll / ROW_H) - 5);
  const last = Math.min(total, Math.ceil((scroll + height) / ROW_H) + 5);

  const need = useMemo(() => {
    const out: number[] = [];
    for (let p = Math.floor(first / PAGE); p <= Math.floor(Math.max(first, last - 1) / PAGE); p++) out.push(p);
    return out;
  }, [first, last]);

  useEffect(() => {
    for (const p of need) {
      if (pages.has(p) || loading.current.has(p) || p * PAGE >= total) continue;
      loading.current.add(p);
      call<Page>('data.page', { start: p * PAGE, count: PAGE })
        .then((pg) => setPages((m) => new Map(m).set(p, pg)))
        .catch((e) => setError(errorText(e)))
        .finally(() => loading.current.delete(p));
    }
  }, [need, pages, total]);

  const rowAt = (r: number) => pages.get(Math.floor(r / PAGE))?.rows[r % PAGE];

  const onKey = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      let [r, c] = active;
      const step = Math.max(1, Math.floor(height / ROW_H) - 1);
      switch (e.key) {
        case 'ArrowDown':
          r = Math.min(total - 1, r + 1);
          break;
        case 'ArrowUp':
          r = Math.max(0, r - 1);
          break;
        case 'ArrowRight':
          c = Math.min(cols.length - 1, c + 1);
          break;
        case 'ArrowLeft':
          c = Math.max(0, c - 1);
          break;
        case 'PageDown':
          r = Math.min(total - 1, r + step);
          break;
        case 'PageUp':
          r = Math.max(0, r - step);
          break;
        case 'Home':
          if (e.ctrlKey) r = 0;
          c = 0;
          break;
        case 'End':
          if (e.ctrlKey) r = total - 1;
          c = cols.length - 1;
          break;
        default:
          return;
      }
      e.preventDefault();
      setActive([r, c]);
      if (cols[c]) props.onCurrent(cols[c].id);
      const el = box.current;
      if (el) {
        const top = r * ROW_H;
        if (top < el.scrollTop) el.scrollTop = top;
        else if (top + ROW_H * 2 > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW_H * 2 - el.clientHeight;
        const cell = el.querySelector<HTMLElement>(`[data-col="${c}"]`);
        cell?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      }
    },
    [active, total, cols, height, props],
  );

  const activeRow = rowAt(active[0]);
  const activeCell = activeRow ? cellView(activeRow.cells[active[1]] ?? null) : null;
  const widths = cols.map((v) => Math.min(220, Math.max(70, v.name.length * 8 + 28)));
  const totalWidth = widths.reduce((a, b) => a + b, 64);

  return (
    <section className="gridwrap" aria-label="Data">
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <p className="sr-only" aria-live="polite">
        {activeRow && cols[active[1]] ? `Row ${activeRow.row}, ${cols[active[1]].name}: ${activeCell?.text || activeCell?.title || 'blank'}` : ''}
      </p>
      <div
        className="grid"
        ref={box}
        role="grid"
        aria-rowcount={total + 1}
        aria-colcount={cols.length + 1}
        aria-label={`Data, ${total} rows and ${cols.length} variables. Use the arrow keys to move between cells.`}
        tabIndex={0}
        onKeyDown={onKey}
        onScroll={(e) => setScroll((e.target as HTMLDivElement).scrollTop)}
      >
        <div className="grid-head" role="row" aria-rowindex={1} style={{ width: totalWidth }}>
          <div className="gcell rownum" role="columnheader">
            Row
          </div>
          {cols.map((v, c) => (
            <div key={v.id} role="columnheader" className={`gcell head ${v.id === props.current ? 'cur' : ''}`} style={{ width: widths[c] }} title={v.label || v.name} onClick={() => props.onCurrent(v.id)}>
              {v.name}
            </div>
          ))}
        </div>
        <div style={{ height: total * ROW_H, position: 'relative', width: totalWidth }}>
          {Array.from({ length: Math.max(0, last - first) }, (_, i) => first + i).map((r) => {
            const row = rowAt(r);
            return (
              <div key={r} role="row" aria-rowindex={r + 2} className="grow" style={{ top: r * ROW_H, height: ROW_H }}>
                <div className="gcell rownum" role="rowheader">
                  {row?.row ?? ''}
                </div>
                {cols.map((v, c) => {
                  const cv = row ? cellView(row.cells[c] ?? null) : { text: '', cls: 'loading' };
                  const isActive = active[0] === r && active[1] === c;
                  return (
                    <div
                      key={v.id}
                      role="gridcell"
                      data-col={c}
                      aria-selected={isActive}
                      className={`gcell ${cv.cls} ${isActive ? 'active' : ''} ${v.type === 'numeric' ? 'num' : ''}`}
                      style={{ width: widths[c] }}
                      title={cv.title}
                      onClick={() => {
                        setActive([r, c]);
                        props.onCurrent(v.id);
                      }}
                    >
                      {cv.cls === 'decl' && <Icon name="step-missing" size={12} />}
                      {cv.cls === 'sys' ? (
                        <>
                          <span aria-hidden="true">∅</span>
                          <span className="sr-only">empty</span>
                        </>
                      ) : (
                        cv.text
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
      <p className="muted small legend">
        <span className="decl swatch">
          <Icon name="step-missing" size={12} /> 99
        </span>{' '}
        declared missing (kept in the data, left out of calculations){' '}
        <span className="sys swatch">∅</span> system missing (an empty cell)
      </p>
    </section>
  );
}

function VarPanel({ v, state }: { v: Variable; state: State }) {
  const [p, setP] = useState<VarProfile | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setP(null);
    setError(null);
    call<VarProfile>('variable.profile', { id: v.id })
      .then(setP)
      .catch((e) => setError(errorText(e)));
  }, [v.id, state]);
  const valid = p?.freqs.filter((f) => f.kind !== 'systemMissing') ?? [];
  const maxCount = Math.max(1, ...valid.map((f) => f.count));
  return (
    <div className="pad">
      <h2 className="mono">{v.name}</h2>
      {v.label && <p>{v.label}</p>}
      <dl className="dict">
        <dt>ID</dt>
        <dd>{v.id}</dd>
        <dt>Original name</dt>
        <dd className="mono">{v.originalName}</dd>
        <dt>Type, level</dt>
        <dd>
          {v.type}, {v.level}
          {v.role === 'identifier' ? ', identifier' : ''}
        </dd>
        <dt>Missing values</dt>
        <dd>{v.missingText || 'none declared'}{v.missing.blank === 'valid' ? '; blank is a valid answer' : ''}</dd>
        {v.valueLabels.length > 0 && (
          <>
            <dt>Value labels</dt>
            <dd>{pairsText(v.valueLabels)}</dd>
          </>
        )}
        {v.scale && (v.scale.scales?.length || v.scale.reversed) ? (
          <>
            <dt>Scale</dt>
            <dd>
              {(v.scale.scales ?? []).join(', ')}
              {v.scale.reversed ? ' (reverse coded)' : ''}
            </dd>
          </>
        ) : null}
        <dt>Origin</dt>
        <dd>{v.origin.kind === 'source' ? 'source file' : `step ${v.origin.step}`}</dd>
      </dl>
      {v.notes.length > 0 && (
        <>
          <h3>Notes</h3>
          {v.notes.map((n, i) => (
            <p key={i}>{n}</p>
          ))}
        </>
      )}
      {v.explanation.length > 0 && (
        <>
          <h3>What was done</h3>
          <ul className="explain">
            {v.explanation.map((e, i) => (
              <li key={i}><Inline text={e} /></li>
            ))}
          </ul>
        </>
      )}
      <h3>Profile</h3>
      {error && <p className="error">{error}</p>}
      {p && (
        <>
          <p className="small">
            {p.valid} valid, {p.declaredMissing} declared missing, {p.systemMissing} system missing; {p.distinct} distinct values.
          </p>
          {p.missingReasons.length > 0 && (
            <p className="small">
              Why values are system missing: {p.missingReasons.map(([why, n]) => `${why} (${n})`).join('; ')}.
            </p>
          )}
          {p.summary && (
            <table className="compact">
              <caption className="sr-only">Summary statistics</caption>
              <tbody>
                <tr>
                  <th scope="row">Mean</th>
                  <td>{fmt(p.summary.mean)}</td>
                  <th scope="row">SD</th>
                  <td>{fmt(p.summary.sd)}</td>
                </tr>
                <tr>
                  <th scope="row">Min</th>
                  <td>{fmt(p.summary.min)}</td>
                  <th scope="row">Max</th>
                  <td>{fmt(p.summary.max)}</td>
                </tr>
                <tr>
                  <th scope="row">Median</th>
                  <td>{fmt(p.summary.median)}</td>
                  <th scope="row">Q1 to Q3</th>
                  <td>
                    {fmt(p.summary.q1)} to {fmt(p.summary.q3)}
                  </td>
                </tr>
              </tbody>
            </table>
          )}
          {p.outOfRange.length > 0 && (
            <p className="warn">
              Outside the declared response options: {p.outOfRange.map(([v, n]) => `${v} (${n})`).join(', ')}
            </p>
          )}
          <figure className="freq">
            <figcaption className="small">Frequencies{p.freqsTruncated ? ' (the 50 most common)' : ''}</figcaption>
            <div aria-hidden="true">
              {valid.slice(0, 25).map((f) => (
                <div key={f.value} className="bar-row">
                  <span className="bar-label" title={f.label ?? ''}>
                    {f.value}
                    {f.label ? ` ${f.label}` : ''}
                  </span>
                  <span className={`bar ${f.kind === 'declaredMissing' ? 'decl' : ''}`} style={{ width: `${(f.count / maxCount) * 100}%` }} />
                  <span className="bar-n">{f.count}</span>
                </div>
              ))}
            </div>
            <p className="sr-only">{p.chartText}</p>
          </figure>
        </>
      )}
    </div>
  );
}
