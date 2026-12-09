// Recipe sharing between projects: take steps from another project's recipe. Its variables are matched here by
// original name, or by the person's choice; each step shows whether it can run here, and why not.

import { useEffect, useState } from 'react';
import { call, errorText, pickFile, pickFolder } from './bridge';
import { Inline } from './Inline';
import type { SchemaDiff, State } from './types';

interface SourceMatch {
  id: string;
  originalName: string;
  varType: string;
  var: string | null;
  matchedBy: string | null;
  used: boolean;
}

type StepCheck = { step: string; title: string; text: string; note?: string } & (
  | { outcome: 'added'; id: string; summary: string }
  | { outcome: 'notChosen' }
  | { outcome: 'skippedThere' }
  | { outcome: 'leftOut'; reason: string }
  | { outcome: 'stopped'; diffs: SchemaDiff[] }
);

interface Plan {
  sources: SourceMatch[];
  steps: StepCheck[];
}

function outcomeText(s: StepCheck): string {
  switch (s.outcome) {
    case 'added':
      return `Will be added as step ${s.id}.`;
    case 'notChosen':
      return 'Not chosen.';
    case 'skippedThere':
      return 'Skipped in its own project, so there is nothing to repeat.';
    case 'leftOut':
      return `Left out: ${s.reason}.`;
    case 'stopped':
      return `Left out: ${s.diffs.map((d) => `${d.what} (expected ${d.expected}, found ${d.found})`).join('; ')}.`;
  }
}

export function AdoptSteps(props: { state: State; onState: (s: State, message?: string) => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [from, setFrom] = useState('');
  const [plan, setPlan] = useState<Plan | null>(null);
  const [mapping, setMapping] = useState<Record<string, string>>({});
  const [chosen, setChosen] = useState<string[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const args = () => ({ path, mapping, steps: chosen ?? undefined });

  useEffect(() => {
    if (!path) return;
    let live = true;
    call<{ from: string; plan: Plan }>('recipe.adoptPlan', args())
      .then((r) => {
        if (!live) return;
        setFrom(r.from);
        setPlan(r.plan);
        if (chosen === null) setChosen(r.plan.steps.map((s) => s.step));
        setError(null);
      })
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path, mapping, chosen]);

  const reset = () => {
    setPath(null);
    setPlan(null);
    setMapping({});
    setChosen(null);
    setError(null);
  };

  if (!path) {
    return (
      <section aria-labelledby="as-title" className="scalelink">
        <h2 id="as-title">Steps from another project</h2>
        <p className="muted">
          Use steps from another project's recipe here, such as a colleague's scoring. Its variables are found here by their original names, or by the variable
          you choose, and each step is checked before anything is added.
        </p>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <div className="row gap">
          <button
            type="button"
            onClick={async () => {
              const p = await pickFolder('Choose another project folder');
              if (p) setPath(p);
            }}
          >
            From a project…
          </button>
          <button
            type="button"
            className="link"
            onClick={async () => {
              const p = await pickFile('Choose a recipe', ['json'], 'Prism Codebook recipe');
              if (p) setPath(p);
            }}
          >
            From a recipe file…
          </button>
        </div>
      </section>
    );
  }

  const needed = plan?.sources.filter((s) => s.used && (!s.var || s.matchedBy === 'chosen')) ?? [];
  const adding = plan?.steps.filter((s) => s.outcome === 'added').length ?? 0;
  return (
    <section aria-labelledby="as-title" className="scalelink">
      <h2 id="as-title">Steps from {from || 'another project'}</h2>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {needed.length > 0 && (
        <>
          <h3>Variables to choose</h3>
          <p className="muted small">These variables of the other recipe have no variable here with the same original name.</p>
          <ul className="plain">
            {needed.map((s) => (
              <li key={s.id}>
                <label>
                  <span className="mono">{s.originalName}</span> ({s.varType}) is{' '}
                  <select value={mapping[s.id] ?? ''} onChange={(e) => setMapping({ ...mapping, [s.id]: e.target.value })}>
                    <option value="">not here</option>
                    {props.state.variables.map((v) => (
                      <option key={v.id} value={v.id}>
                        {v.name}
                      </option>
                    ))}
                  </select>
                </label>
              </li>
            ))}
          </ul>
        </>
      )}
      {plan && (
        <>
          <h3>Steps</h3>
          <ol className="plain">
            {plan.steps.map((s) => {
              // A step that cannot run here is shown unticked; it stays chosen, so it comes back ticked if a variable
              // chosen above makes it fit.
              const blocked = s.outcome === 'skippedThere' || s.outcome === 'leftOut' || s.outcome === 'stopped';
              return (
              <li key={s.step}>
                <label>
                  <input
                    type="checkbox"
                    checked={!blocked && (chosen?.includes(s.step) ?? true)}
                    disabled={blocked}
                    onChange={(e) => {
                      const c = chosen ?? plan.steps.map((x) => x.step);
                      setChosen(e.target.checked ? [...c, s.step] : c.filter((x) => x !== s.step));
                    }}
                  />{' '}
                  <strong>{s.title}</strong> <span className="muted small">step {s.step} there</span>
                </label>
                <div>
                  <Inline text={s.text} />
                </div>
                <div className={s.outcome === 'added' ? 'muted small' : 'warn small'}>
                  <Inline text={outcomeText(s)} />
                </div>
              </li>
              );
            })}
          </ol>
        </>
      )}
      <div className="row gap">
        <button
          type="button"
          disabled={!plan || adding === 0 || busy}
          onClick={async () => {
            setBusy(true);
            setError(null);
            try {
              const out = await call<{ state: State; plan: Plan }>('recipe.adopt', args());
              const n = out.plan.steps.filter((s) => s.outcome === 'added').length;
              props.onState(out.state, `Added ${n} step${n === 1 ? '' : 's'} from ${from}.`);
              reset();
            } catch (e) {
              setError(errorText(e));
            } finally {
              setBusy(false);
            }
          }}
        >
          Add {adding} step{adding === 1 ? '' : 's'}
        </button>
        <button type="button" className="link" onClick={reset}>
          Cancel
        </button>
      </div>
    </section>
  );
}
