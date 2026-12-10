// The recipe, one tab away from the data: every step in order with its settings, result, note and date, and the
// version history.

import { useEffect, useState } from 'react';
import { call, errorText } from './bridge';
import { Inline } from './Inline';
import { Icon, stepIcon } from './Icon';
import emptyRecipe from './assets/illustrations/empty-recipe.svg?raw';
import { ScaleLink } from './ScaleLink';
import { TemplateLink } from './TemplateLink';
import { AdoptSteps } from './AdoptSteps';
import { EffectList } from './EffectList';
import { StepBuilder } from './StepBuilder';
import type { Effect, OpenStep, State, StepView } from './types';
import { shortDate } from './util';

export function RecipeView(props: { state: State; onState: (s: State, message?: string) => void }) {
  const { state } = props;
  return (
    <main className="pad recipeview" aria-labelledby="rv-title">
      <h1 id="rv-title">Recipe, version {state.recipe.version}</h1>
      <p className="muted">
        Source {state.source.file} (SHA-256 <span className="mono small">{state.source.sha256.slice(0, 16)}…</span>), {state.sourceRows} rows. The steps below turn it into
        the current dataset of {state.rows} rows and {state.variables.length} variables.
      </p>
      {state.recipe.steps.length === 0 ? (
        <div className="empty">
          <span className="illustration" aria-hidden="true" dangerouslySetInnerHTML={{ __html: emptyRecipe }} />
          <h2>No steps yet</h2>
          <p className="muted">Choose a step in the step builder on the Data tab, preview it, then apply it.</p>
        </div>
      ) : (
        <ol className="steps">
          {state.recipe.steps.map((s, at) => (
            <StepItem key={s.id} s={s} at={at} state={state} onState={props.onState} />
          ))}
        </ol>
      )}
      <AdoptSteps state={state} onState={props.onState} />
      <TemplateLink state={state} onState={props.onState} />
      <ScaleLink state={state} onState={props.onState} />
      <h2>History</h2>
      <ul className="history">
        {[...state.recipe.history].reverse().map((h) => (
          <li key={h.version}>
            <strong>Version {h.version}</strong> <span className="muted">{shortDate(h.date)}</span>: <Inline text={h.summary} />
          </li>
        ))}
      </ul>
    </main>
  );
}

const NO_VARS: string[] = [];

function StepItem(props: { s: StepView; at: number; state: State; onState: (s: State, m?: string) => void }) {
  const { s, at, state } = props;
  const steps = state.recipe.steps;
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<OpenStep | null>(null);
  const [placing, setPlacing] = useState(false);
  const [place, setPlace] = useState('');
  // A move that would change the data waits here for the person's decision.
  const [waiting, setWaiting] = useState<{ to: number; effect: Effect } | null>(null);
  // Any change to the recipe makes what is open here out of date.
  useEffect(() => {
    setOpen(null);
    setPlacing(false);
    setPlace('');
    setWaiting(null);
    setError(null);
  }, [state.recipe.version]);

  async function change() {
    setError(null);
    setWaiting(null);
    setPlacing(false);
    try {
      setOpen(await call<OpenStep>('step.open', { id: s.id }));
    } catch (e) {
      setError(errorText(e));
    }
  }

  async function move(to: number, confirm = false) {
    setError(null);
    setWaiting(null);
    try {
      const r = await call<{ needsConfirm?: boolean; effect: Effect; state?: State }>('step.move', { id: s.id, to, confirm });
      if (r.state) props.onState(r.state, `Moved step ${s.id}.${confirm ? '' : ' The final data stay the same.'}`);
      else setWaiting({ to, effect: r.effect });
    } catch (e) {
      setError(errorText(e));
    }
  }

  const [editing, setEditing] = useState(false);
  const [note, setNote] = useState(s.note ?? '');
  const r = s.result;
  const skipped = s.status.state === 'skipped';
  return (
    <li className={`step ${skipped ? 'skipped' : ''}`} value={at + 1}>
      <h3 className="with-icon">
        <Icon name={stepIcon(s.step.type)} />
        {s.title} <span className="muted small">step {s.id}, {shortDate(s.applied)}</span>
      </h3>
      <p><Inline text={s.description} /></p>
      {skipped && s.status.state === 'skipped' && <p className="warn">Skipped: {s.status.reason || 'no reason given'}</p>}
      {r?.result === 'reproduced' && <p className="small"><Inline text={r.outcome.summary} /></p>}
      {r?.result === 'reproduced' &&
        r.outcome.warnings.map((w) => (
          <p key={w} className="warn small">
            {w}
          </p>
        ))}
      {r?.result === 'failed' && (
        <p className="error">
          <Icon name="status-error" /> {r.error}
        </p>
      )}
      {editing ? (
        <div className="row gap">
          <label className="field grow">
            <span>Note</span>
            <input value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <button
            type="button"
            onClick={async () => {
              try {
                props.onState(await call<State>('step.note', { id: s.id, note }), 'Note saved.');
                setEditing(false);
              } catch (e) {
                setError(errorText(e));
              }
            }}
          >
            Save note
          </button>
        </div>
      ) : (
        s.note && <p className="note">Note: {s.note}</p>
      )}
      {error && (
        <p className="error" role="alert">
          <Icon name="status-error" /> {error}
        </p>
      )}
      {waiting && (
        <div className="banner warn" role="alert">
          <Icon name="status-warn" />
          <div>
            <strong>Moving step {s.id} changes the final data.</strong>
            <EffectList e={waiting.effect} />
            <div className="row gap">
              <button type="button" onClick={() => move(waiting.to, true)}>
                Move it anyway
              </button>
              <button type="button" className="link" onClick={() => setWaiting(null)}>
                Leave it where it is
              </button>
            </div>
          </div>
        </div>
      )}
      {placing && (
        <div className="row gap">
          <label className="field">
            <span>Move step {s.id} to</span>
            <select value={place} onChange={(e) => setPlace(e.target.value)}>
              <option value="">Choose a place</option>
              {at > 0 && <option value="0">The start</option>}
              {steps.map((o, k) => {
                // The place after a step, counted without the step that moves.
                const to = k < at ? k + 1 : k;
                return k === at || to === at ? null : (
                  <option key={o.id} value={to}>
                    After {o.id}, {o.title}
                  </option>
                );
              })}
            </select>
          </label>
          <button type="button" disabled={place === ''} onClick={() => move(Number(place))}>
            Move
          </button>
        </div>
      )}
      {open && (
        <StepBuilder
          state={{ ...state, variables: open.variables, rows: open.rows }}
          selected={NO_VARS}
          editing={open}
          onCancel={() => setOpen(null)}
          onApplied={(st, m) => props.onState(st, m)}
        />
      )}
      <div className="row gap wrap">
        {!open && (
          <button type="button" className="link" onClick={change} aria-label={`Change step ${s.id}`}>
            <Icon name="edit" size={14} />
            Change step
          </button>
        )}
        <button type="button" className="link" disabled={at === 0} onClick={() => move(at - 1)} aria-label={`Move step ${s.id} up`}>
          <Icon name="move-up" size={14} />
          Move up
        </button>
        <button type="button" className="link" disabled={at === steps.length - 1} onClick={() => move(at + 1)} aria-label={`Move step ${s.id} down`}>
          <Icon name="move-down" size={14} />
          Move down
        </button>
        {steps.length > 2 && (
          <button type="button" className="link" aria-expanded={placing} onClick={() => setPlacing(!placing)} aria-label={`Move step ${s.id} to a place you choose`}>
            Move to…
          </button>
        )}
        <button
          type="button"
          className="link"
          onClick={() => {
            setNote(s.note ?? '');
            setEditing(!editing);
          }}
        >
          {editing ? 'Cancel' : s.note ? 'Edit note' : 'Add note'}
        </button>
        <button
          type="button"
          className="link danger"
          onClick={async () => {
            if (!window.confirm(`Remove step ${s.id} (${s.title})? The recipe keeps a record in its history, and Undo brings the step back.`)) return;
            setError(null);
            try {
              props.onState(await call<State>('step.remove', { id: s.id }), `Removed step ${s.id}.`);
            } catch (e) {
              setError(errorText(e));
            }
          }}
        >
          <Icon name="remove" size={14} />
          Remove step
        </button>
      </div>
    </li>
  );
}
