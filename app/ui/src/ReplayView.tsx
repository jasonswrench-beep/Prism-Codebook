// Replay: run the recipe on a new file. Every step either reproduces or the replay stops at the first step whose inputs
// no longer match and shows the difference. The user maps the column, updates the step or skips it; the decisions are
// recorded in a new recipe version when the replay is accepted.

import { useState } from 'react';
import { call, errorText, pickFolder } from './bridge';
import { Icon, stepIcon } from './Icon';
import { Inline } from './Inline';
import { KINDS } from './StepBuilder';
import emptyWaves from './assets/illustrations/empty-waves.svg?raw';
import type { Decisions, ReplayState, State, StepKind } from './types';
import { baseName } from './ImportView';

export function ReplayStart(props: { state: State; busy: boolean; onStart: (withRecipe: boolean) => void }) {
  const steps = props.state.recipe.steps;
  const kinds = [...new Set(steps.map((s) => s.step.type))];
  return (
    <main className="view" aria-labelledby="rs-title">
      <div className="viewhead">
        <div>
          <h1 id="rs-title">Replay</h1>
          <p className="muted">Run this project's recipe on the next data file. Every step either reproduces or the replay stops and shows what changed.</p>
        </div>
      </div>
      <section className="panelcard" aria-labelledby="rs-recipe">
        <h2 id="rs-recipe">Recipe version {props.state.recipe.version}</h2>
        <dl className="stats">
          <div className="stat">
            <dt>Steps</dt>
            <dd>{steps.length}</dd>
          </div>
          <div className="stat">
            <dt>Variables</dt>
            <dd>{props.state.variables.length}</dd>
          </div>
          <div className="stat">
            <dt>Waves so far</dt>
            <dd>{props.state.sources.length}</dd>
          </div>
        </dl>
        {kinds.length > 0 && (
          <ul className="kindlist">
            {kinds.map((k) => (
              <li key={k}>
                <Icon name={stepIcon(k)} />
                {steps.filter((s) => s.step.type === k).length} × {KINDS.find((x) => x.type === k)?.label ?? k}
              </li>
            ))}
          </ul>
        )}
      </section>
      <div className="empty">
        <span className="illustration" aria-hidden="true" dangerouslySetInnerHTML={{ __html: emptyWaves }} />
        <h2>Choose the next data file</h2>
        <p className="muted">The file is read with the same settings and matched to the recipe's variables by name. Nothing is changed until you accept the replay.</p>
        <div className="row gap centered">
          <button type="button" className="primary" disabled={props.busy} onClick={() => props.onStart(false)}>
            <Icon name="file-add" />
            Choose the data file
          </button>
          <button type="button" disabled={props.busy} onClick={() => props.onStart(true)}>
            <Icon name="template" />
            Use a recipe from another project
          </button>
        </div>
      </div>
    </main>
  );
}

export function ReplayView(props: { replay: ReplayState; state: State | null; onReplay: (r: ReplayState | null) => void; onState: (s: State, m?: string) => void }) {
  const r = props.replay;
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const d = r.decisions;
  const stopped = r.steps.find((s) => s.id === r.stoppedAt);

  async function decide(nd: Decisions) {
    setError(null);
    setBusy(true);
    try {
      props.onReplay(await call<ReplayState>('replay.decide', { decisions: nd }));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function accept() {
    setError(null);
    let folder: string | null = null;
    if (!r.fromProject) {
      folder = await pickFolder('Choose an empty folder for the new project');
      if (!folder) return;
    }
    setBusy(true);
    try {
      const s = await call<State>('replay.accept', folder ? { folder } : {});
      props.onReplay(null);
      props.onState(s, `Replay accepted. ${baseName(r.path)} is now the active source; the replay report is in the project's replays folder.`);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const name = (id: string) => props.state?.variables.find((v) => v.id === id)?.name ?? id;

  return (
    <main className="view replayview" aria-labelledby="rp-title">
      <div className="viewhead">
        <div>
          <h1 id="rp-title">Replay</h1>
          <p className="muted">
            Recipe version {r.recipeVersion} on <span className="filename">{baseName(r.path)}</span>
          </p>
        </div>
      </div>
      <p role="status" className={`banner ${r.complete ? 'ok' : 'warn'}`}>
        <Icon name={r.complete ? 'status-ok' : 'status-warn'} />
        {r.complete ? `Every step was reproduced or decided. The result has ${r.rows} rows.` : `Stopped at step ${r.stoppedAt}: its inputs no longer match. Decide below, then the replay runs again.`}
      </p>
      {error && (
        <p className="banner error" role="alert">
          <Icon name="status-error" />
          {error}
        </p>
      )}
      {(r.run.import.unmatched.length > 0 || r.run.import.newColumns.length > 0 || r.run.import.typeChanges.length > 0) && (
        <section className="panelcard">
          <h2>Columns</h2>
          {r.run.import.unmatched.map((u) => (
            <div key={u.id} className="decision">
              <p>
                Variable <span className="mono">{u.originalName}</span> ({u.id}) has no column in this file.
              </p>
              <label className="field">
                <span>Read it from column</span>
                <select
                  value={d.mappings.find((m) => m.id === u.id)?.column ?? ''}
                  onChange={(e) =>
                    decide({ ...d, mappings: [...d.mappings.filter((m) => m.id !== u.id), ...(e.target.value ? [{ id: u.id, column: e.target.value }] : [])] })
                  }
                  disabled={busy}
                >
                  <option value="">Choose a column</option>
                  {[...u.candidates, ...r.columns.filter((c) => !u.candidates.includes(c))].map((c) => (
                    <option key={c} value={c}>
                      {c}
                      {u.candidates[0] === c ? ' (closest name)' : ''}
                    </option>
                  ))}
                </select>
              </label>
            </div>
          ))}
          {r.run.import.typeChanges.map((t) => (
            <p key={t.id} className="warn-text">
              Column <span className="mono">{t.column}</span> was {t.expected} and now reads as {t.found} (for example {t.examples.join(', ')}).
            </p>
          ))}
          {d.mappings
            .filter((m) => !r.run.import.unmatched.some((u) => u.id === m.id))
            .map((m) => (
              <p key={m.id}>
                Mapped: column <span className="mono">{m.column}</span> is variable {m.id}.{' '}
                <button type="button" className="link" onClick={() => decide({ ...d, mappings: d.mappings.filter((x) => x.id !== m.id) })}>
                  Undo
                </button>
              </p>
            ))}
          {r.run.import.newColumns.length > 0 && (
            <p className="muted">
              Columns not in the recipe: {r.run.import.newColumns.join(', ')}. They are kept with new IDs.
            </p>
          )}
        </section>
      )}
      <h2>Steps</h2>
      <ol className="steps">
        {r.steps.map((s) => {
          const log = s.log;
          return (
            <li key={s.id} className={`step res-${log?.result ?? 'notRun'}`}>
              <h3>
                <Icon name={stepIcon(s.step.type)} /> {s.title} <span className="muted small">step {s.id}</span> <span className={`badge b-${log?.result}`}>{label(log?.result)}</span>
              </h3>
              <p><Inline text={s.description} /></p>
              {log?.result === 'reproduced' && <p className="small"><Inline text={log.outcome?.summary} /></p>}
              {log?.result === 'reproduced' && (log.outcome?.warnings ?? []).map((w, i) => (
                <p key={i} className="warn small" role="status">
                  <Inline text={w} />
                </p>
              ))}
              {log?.result === 'failed' && <p className="error">{log.error}</p>}
              {log?.result === 'skipped' && <p className="small">Skipped{log.reason ? `: ${log.reason}` : ''}.</p>}
              {log?.result === 'stopped' && (
                <table className="datatable">
                  <caption>What changed</caption>
                  <thead>
                    <tr>
                      <th scope="col">Variable</th>
                      <th scope="col">Difference</th>
                      <th scope="col">Expected</th>
                      <th scope="col">Found</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(log.diffs ?? []).map((x, i) => (
                      <tr key={i}>
                        <td className="mono">{name(x.var)}</td>
                        <td>{x.what}</td>
                        <td>{x.expected}</td>
                        <td>{x.found}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
              {s === stopped && (
                <StopDecision
                  step={s.step}
                  id={s.id}
                  changed={(log?.diffs ?? []).filter((x) => x.what === 'response scale changed').map((x) => x.var)}
                  name={name}
                  d={d}
                  decide={decide}
                  busy={busy}
                />
              )}
              {d.updates.some((u) => u.step === s.id) && (
                <p className="note">
                  Updated settings for this wave.{' '}
                  <button type="button" className="link" onClick={() => decide({ ...d, updates: d.updates.filter((u) => u.step !== s.id) })}>
                    Undo
                  </button>
                </p>
              )}
              {d.skips.some((u) => u.step === s.id) && (
                <p className="note">
                  Skipped by your decision.{' '}
                  <button type="button" className="link" onClick={() => decide({ ...d, skips: d.skips.filter((u) => u.step !== s.id) })}>
                    Undo
                  </button>
                </p>
              )}
            </li>
          );
        })}
      </ol>
      <div className="footbar row gap">
        <button type="button" className="primary" disabled={!r.complete || busy} aria-describedby={r.complete ? undefined : 'accept-why'} onClick={accept}>
          <Icon name="apply" />
          {r.fromProject ? 'Accept: make this file the active source' : 'Accept and make a project'}
        </button>
        <button
          type="button"
          onClick={async () => {
            await call('replay.cancel');
            props.onReplay(null);
          }}
        >
          Cancel the replay
        </button>
      </div>
      {!r.complete && (
        <p id="accept-why" className="muted small">
          Accepting is possible once every step has run. Decide on the stopped step first.
        </p>
      )}
    </main>
  );
}

function label(r?: string): string {
  switch (r) {
    case 'reproduced':
      return 'reproduced';
    case 'stopped':
      return 'stopped';
    case 'failed':
      return 'failed';
    case 'skipped':
      return 'skipped';
    default:
      return 'not run';
  }
}

type ItemScale = { var: string; min: number; max: number };

/** The scale a Reverse code step uses for one item: its own if it has one, otherwise the step's. */
function itemScale(s: StepKind, v: string): [number, number] {
  const own = ((s.scales as ItemScale[] | undefined) ?? []).find((x) => x.var === v);
  return own ? [own.min, own.max] : [Number(s.min), Number(s.max)];
}

/**
 * The step with a new scale for the items whose scale changed, and only those. When every item changed, the step's
 * own scale changes and no item keeps one of its own.
 */
export function rescaled(s: StepKind, changed: string[], min: number, max: number): StepKind {
  const vars = (s.vars as string[]) ?? [];
  const own = ((s.scales as ItemScale[] | undefined) ?? []).filter((x) => !changed.includes(x.var));
  if (changed.length === 0 || vars.every((v) => changed.includes(v))) {
    return { ...s, min, max, scales: own.length ? own : undefined };
  }
  const scales = [...own, ...changed.map((v) => ({ var: v, min, max }))].filter((x) => x.min !== Number(s.min) || x.max !== Number(s.max));
  return { ...s, scales: scales.length ? scales : undefined };
}

function StopDecision(props: { step: StepKind; id: string; changed: string[]; name: (id: string) => string; d: Decisions; decide: (d: Decisions) => void; busy: boolean }) {
  const [reason, setReason] = useState('');
  const s = props.step;
  const vars = (s.vars as string[]) ?? [];
  const first = props.changed[0] ? itemScale(s, props.changed[0]) : [s.min, s.max];
  const [min, setMin] = useState(String(first[0] ?? ''));
  const [max, setMax] = useState(String(first[1] ?? ''));
  const moving = props.changed.length ? vars.filter((v) => props.changed.includes(v)) : vars;
  const staying = vars.filter((v) => !moving.includes(v));
  const list = (ids: string[]) => {
    const n = ids.map(props.name);
    return n.length < 3 ? n.join(' and ') : `${n.slice(0, -1).join(', ')}, and ${n[n.length - 1]}`;
  };
  const keeps = staying.map((v) => itemScale(s, v).join(' to ')).filter((x, i, a) => a.indexOf(x) === i);
  return (
    <div className="decision">
      <p>Decide how to go on. The decision is recorded in a new recipe version.</p>
      {s.type === 'reverseCode' && (
        <div className="row gap wrap">
          <label className="field">
            <span>New scale minimum</span>
            <input value={min} onChange={(e) => setMin(e.target.value)} size={4} />
          </label>
          <label className="field">
            <span>New scale maximum</span>
            <input value={max} onChange={(e) => setMax(e.target.value)} size={4} />
          </label>
          <button
            type="button"
            disabled={props.busy}
            onClick={() => props.decide({ ...props.d, updates: [...props.d.updates.filter((u) => u.step !== props.id), { step: props.id, kind: rescaled(s, props.changed, Number(min), Number(max)) }] })}
          >
            Update the step
          </button>
          <p className="muted small" id="rescale-who">
            {staying.length
              ? `Only ${list(moving)} ${moving.length === 1 ? 'moves' : 'move'} to the new scale. ${list(staying)} ${staying.length === 1 ? 'stays' : 'stay'} on ${keeps.join(' and ')}, as before.`
              : `${list(moving)} ${moving.length === 1 ? 'moves' : 'all move'} to the new scale.`}
          </p>
        </div>
      )}
      <div className="row gap wrap">
        <label className="field grow">
          <span>Reason for skipping</span>
          <input value={reason} onChange={(e) => setReason(e.target.value)} placeholder="Why this step does not apply to this file" />
        </label>
        <button type="button" disabled={props.busy} onClick={() => props.decide({ ...props.d, skips: [...props.d.skips.filter((x) => x.step !== props.id), { step: props.id, reason }] })}>
          Skip this step
        </button>
      </div>
      <p className="small muted">A missing or renamed column is resolved by mapping it in the Columns section above.</p>
    </div>
  );
}
