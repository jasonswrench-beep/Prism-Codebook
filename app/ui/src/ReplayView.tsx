// Replay: run the recipe on a new file. Every step either reproduces or the replay stops at the first step whose inputs
// no longer match and shows the difference. The user maps the column, updates the step or skips it; the decisions are
// recorded in a new recipe version when the replay is accepted.

import { useState } from 'react';
import { call, errorText, pickFolder } from './bridge';
import { Inline } from './Inline';
import type { Decisions, ReplayState, State, StepKind } from './types';
import { baseName } from './ImportView';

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
    <main className="pad replayview" aria-labelledby="rp-title">
      <h1 id="rp-title">
        Replay of recipe version {r.recipeVersion} on {baseName(r.path)}
      </h1>
      <p role="status" className={r.complete ? 'ok' : 'warn'}>
        {r.complete ? `Every step was reproduced or decided. The result has ${r.rows} rows.` : `Stopped at step ${r.stoppedAt}: its inputs no longer match. Decide below, then the replay runs again.`}
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {(r.run.import.unmatched.length > 0 || r.run.import.newColumns.length > 0 || r.run.import.typeChanges.length > 0) && (
        <section>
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
            <p key={t.id} className="warn">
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
                {s.title} <span className="muted small">step {s.id}</span> <span className={`badge b-${log?.result}`}>{label(log?.result)}</span>
              </h3>
              <p><Inline text={s.description} /></p>
              {log?.result === 'reproduced' && <p className="small"><Inline text={log.outcome?.summary} /></p>}
              {log?.result === 'failed' && <p className="error">{log.error}</p>}
              {log?.result === 'skipped' && <p className="small">Skipped{log.reason ? `: ${log.reason}` : ''}.</p>}
              {log?.result === 'stopped' && (
                <table className="compact">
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
              {s === stopped && <StopDecision step={s.step} id={s.id} d={d} decide={decide} busy={busy} />}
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
      <div className="row gap">
        <button type="button" className="primary" disabled={!r.complete || busy} aria-describedby={r.complete ? undefined : 'accept-why'} onClick={accept}>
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

function StopDecision(props: { step: StepKind; id: string; d: Decisions; decide: (d: Decisions) => void; busy: boolean }) {
  const [reason, setReason] = useState('');
  const s = props.step;
  const [min, setMin] = useState(String(s.min ?? ''));
  const [max, setMax] = useState(String(s.max ?? ''));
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
            onClick={() => props.decide({ ...props.d, updates: [...props.d.updates.filter((u) => u.step !== props.id), { step: props.id, kind: { ...s, min: Number(min), max: Number(max) } }] })}
          >
            Update the step
          </button>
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
