// The recipe, one tab away from the data: every step in order with its settings, result, note and date, and the
// version history.

import { useState } from 'react';
import { call, errorText } from './bridge';
import { Inline } from './Inline';
import { Icon, stepIcon } from './Icon';
import emptyRecipe from './assets/illustrations/empty-recipe.svg?raw';
import { ScaleLink } from './ScaleLink';
import { TemplateLink } from './TemplateLink';
import { AdoptSteps } from './AdoptSteps';
import type { State, StepView } from './types';
import { shortDate } from './util';

export function RecipeView(props: { state: State; onState: (s: State, message?: string) => void }) {
  const { state } = props;
  const [error, setError] = useState<string | null>(null);
  return (
    <main className="pad recipeview" aria-labelledby="rv-title">
      <h1 id="rv-title">Recipe, version {state.recipe.version}</h1>
      <p className="muted">
        Source {state.source.file} (SHA-256 <span className="mono small">{state.source.sha256.slice(0, 16)}…</span>), {state.sourceRows} rows. The steps below turn it into
        the current dataset of {state.rows} rows and {state.variables.length} variables.
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {state.recipe.steps.length === 0 ? (
        <div className="empty">
          <span className="illustration" aria-hidden="true" dangerouslySetInnerHTML={{ __html: emptyRecipe }} />
          <h2>No steps yet</h2>
          <p className="muted">Choose a step in the step builder on the Data tab, preview it, then apply it.</p>
        </div>
      ) : (
        <ol className="steps">
          {state.recipe.steps.map((s) => (
            <StepItem key={s.id} s={s} onState={props.onState} onError={setError} />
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

function StepItem(props: { s: StepView; onState: (s: State, m?: string) => void; onError: (e: string | null) => void }) {
  const { s } = props;
  const [editing, setEditing] = useState(false);
  const [note, setNote] = useState(s.note ?? '');
  const r = s.result;
  const skipped = s.status.state === 'skipped';
  return (
    <li className={`step ${skipped ? 'skipped' : ''}`}>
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
                props.onError(errorText(e));
              }
            }}
          >
            Save note
          </button>
        </div>
      ) : (
        s.note && <p className="note">Note: {s.note}</p>
      )}
      <div className="row gap">
        <button type="button" className="link" onClick={() => setEditing(!editing)}>
          {editing ? 'Cancel' : s.note ? 'Edit note' : 'Add note'}
        </button>
        <button
          type="button"
          className="link danger"
          onClick={async () => {
            if (!window.confirm(`Remove step ${s.id} (${s.title})? The recipe keeps a record in its history.`)) return;
            props.onError(null);
            try {
              props.onState(await call<State>('step.remove', { id: s.id }), `Removed step ${s.id}.`);
            } catch (e) {
              props.onError(errorText(e));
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
