// Dictionary templates: one table (or another project's dictionary) that sets labels, levels, value labels and
// missing values for many variables at once. The plan is shown first, and its steps are added together or not at all.

import { useState } from 'react';
import { call, errorText, pickFile, pickSave } from './bridge';
import { Inline } from './Inline';
import type { State } from './types';

interface Plan {
  steps: { text: string }[];
  matched: { place: string; name: string; vars: string[] }[];
  unmatched: string[];
  unchanged: string[];
  notMentioned: number;
  notes: string[];
}

export function TemplateLink(props: { state: State; onState: (s: State, message?: string) => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const file = path ? path.split(/[\\/]/).pop() : '';

  const load = async (p: string) => {
    setError(null);
    setMessage(null);
    try {
      setPlan(await call<Plan>('template.plan', { path: p }));
      setPath(p);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <section aria-labelledby="tl-title" className="scalelink">
      <h2 id="tl-title">Dictionary template</h2>
      {!plan && (
        <>
          <p className="muted">
            Describe many variables at once from a table with the columns Name, New name, Label, Level, Value labels and Missing values, or from the dictionary or Excel
            file exported by another project. A name with <span className="mono">*</span> stands for many variables (<span className="mono">trust_*</span>). An empty
            cell leaves that part as it is, and <span className="mono">none</span> clears value labels or missing values. Write value labels as{' '}
            <span className="mono">1 = Low; 5 = High</span> and missing values as <span className="mono">99 = Prefer not to answer; 900 to 999</span>.
          </p>
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
          {message && <p role="status">{message}</p>}
          <div className="row gap">
            <button
              type="button"
              onClick={async () => {
                const p = await pickFile('Choose a dictionary template', ['csv', 'txt', 'tsv', 'xlsx', 'xls', 'json'], 'Template or dictionary');
                if (p) await load(p);
              }}
            >
              Use a template…
            </button>
            <button
              type="button"
              className="link"
              onClick={async () => {
                setError(null);
                const p = await pickSave('Save a dictionary template', 'dictionary-template.csv', ['csv'], 'CSV template');
                if (!p) return;
                try {
                  await call('template.write', { path: p });
                  setMessage(`Saved a template filled in from the current data, one row per variable: ${p}`);
                } catch (e) {
                  setError(errorText(e));
                }
              }}
            >
              Save the current dictionary as a template…
            </button>
          </div>
        </>
      )}
      {plan && (
        <>
          <p>
            From <strong>{file}</strong>: {plan.matched.reduce((n, m) => n + m.vars.length, 0)} variables named, {plan.unchanged.length} already as it says,{' '}
            {plan.notMentioned} not mentioned and left as they are.
          </p>
          {error && (
            <p className="error" role="alert">
              {error}
            </p>
          )}
          {plan.unmatched.length > 0 && <p className="warn small">Matching no variable: {plan.unmatched.join(', ')}.</p>}
          {plan.notes.map((n) => (
            <p key={n} className="warn small">
              <Inline text={n} />
            </p>
          ))}
          {plan.steps.length === 0 ? (
            <p>The template changes nothing in the data.</p>
          ) : (
            <>
              <h3>Steps to add, as one recipe version</h3>
              <ol>
                {plan.steps.map((s, k) => (
                  <li key={k}>
                    <Inline text={s.text} />
                  </li>
                ))}
              </ol>
            </>
          )}
          <div className="row gap">
            <button
              type="button"
              disabled={plan.steps.length === 0 || busy}
              onClick={async () => {
                setBusy(true);
                setError(null);
                try {
                  const out = await call<{ added: string[]; state: State }>('template.apply', { path });
                  props.onState(out.state, `Added ${out.added.length} steps from the template ${file}.`);
                  setPlan(null);
                  setPath(null);
                } catch (e) {
                  setError(errorText(e));
                } finally {
                  setBusy(false);
                }
              }}
            >
              Add these steps
            </button>
            <button
              type="button"
              className="link"
              onClick={() => {
                setPlan(null);
                setPath(null);
                setError(null);
              }}
            >
              Cancel
            </button>
          </div>
        </>
      )}
    </section>
  );
}
