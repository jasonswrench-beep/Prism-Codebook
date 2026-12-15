// Linking a Prism Survey scale: read a .pscale file, choose the column that holds each item, check the plan, and add
// every step at once (value labels, scale membership, reverse coding and scores).

import { useEffect, useState } from 'react';
import { call, errorText, pickFile } from './bridge';
import { Inline } from './Inline';
import type { State } from './types';

interface ItemMatch {
  number: number;
  wording: string;
  reverse: 'notReversed' | 'suggested' | 'confirmed';
  var: string | null;
  matchedBy: 'label' | 'name' | 'chosen' | null;
}

interface ScaleRead {
  file: string;
  title: string;
  shortName: string | null;
  points: number;
  min: number;
  max: number;
  labels: (string | null)[];
  subscales: { name: string; items: number[] }[];
  items: ItemMatch[];
  stems: string[];
  shareAnswered: number;
}

interface Plan {
  steps: { text: string }[];
  notes: string[];
}

interface Options {
  reverseInto: 'newVariables' | 'inPlace';
  suffix: string;
  includeSuggested: boolean;
  scores: boolean;
  minAnswered: number;
}

const REVERSE_WORD: Record<ItemMatch['reverse'], string> = { notReversed: '', suggested: 'reversal suggested, not confirmed', confirmed: 'reversed' };

export function ScaleLink(props: { state: State; onState: (s: State, message?: string) => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [scale, setScale] = useState<ScaleRead | null>(null);
  const [mapping, setMapping] = useState<Record<number, string>>({});
  const [opts, setOpts] = useState<Options>({ reverseInto: 'newVariables', suffix: '_r', includeSuggested: false, scores: true, minAnswered: 1 });
  const [share, setShare] = useState('100');
  const [plan, setPlan] = useState<Plan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const numeric = props.state.variables.filter((v) => v.type === 'numeric');

  const load = async (p: string, stem?: string) => {
    setError(null);
    try {
      const r = await call<ScaleRead>('scale.read', { path: p, stem });
      setPath(p);
      setScale(r);
      const m: Record<number, string> = {};
      for (const it of r.items) if (it.var) m[it.number] = it.var;
      setMapping(m);
      // The scale's own rule for how many items must be answered, until the person changes it.
      if (p !== path) {
        setOpts((o) => ({ ...o, minAnswered: r.shareAnswered }));
        setShare(String(Math.round(r.shareAnswered * 10000) / 100));
      }
    } catch (e) {
      setError(errorText(e));
    }
  };

  const args = () => ({
    path,
    mapping: Object.entries(mapping)
      .filter(([, v]) => v)
      .map(([k, v]) => ({ item: Number(k), var: v })),
    options: opts,
  });

  useEffect(() => {
    if (!scale || !path) return;
    let live = true;
    call<Plan>('scale.plan', args())
      .then((p) => {
        if (!live) return;
        setPlan(p);
        setPlanError(null);
      })
      .catch((e) => {
        if (!live) return;
        setPlan(null);
        setPlanError(errorText(e));
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scale, path, mapping, opts]);

  if (!scale) {
    return (
      <section aria-labelledby="sl-title" className="scalelink">
        <h2 id="sl-title">Prism Survey scale</h2>
        <p className="muted">
          Bring in a scale saved by Prism Survey (a .pscale file). Its response labels, reversed items, subscales and scoring become steps in this recipe.
        </p>
        {error && (
          <p className="error" role="alert">
            {error}
          </p>
        )}
        <button
          type="button"
          onClick={async () => {
            const p = await pickFile('Choose a Prism Survey scale', ['pscale'], 'Prism Survey scale');
            if (p) await load(p);
          }}
        >
          Link a scale…
        </button>
      </section>
    );
  }

  const used = Object.values(mapping).filter(Boolean);
  return (
    <section aria-labelledby="sl-title" className="scalelink">
      <h2 id="sl-title">Link the scale "{scale.title}"</h2>
      <p className="muted">
        From {scale.file}: {scale.items.length} items on a {scale.min} to {scale.max} response scale
        {scale.subscales.length > 0 && `, with ${scale.subscales.length} subscale${scale.subscales.length === 1 ? '' : 's'} (${scale.subscales.map((s) => s.name).join(', ')})`}.
      </p>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      {scale.stems.length > 1 && (
        <label className="field">
          <span>Columns named</span>
          <select onChange={(e) => path && load(path, e.target.value)} defaultValue={scale.stems[0]}>
            {scale.stems.map((s) => (
              <option key={s} value={s}>
                {s} followed by the item number
              </option>
            ))}
          </select>
        </label>
      )}
      <table className="compact">
        <caption>Which column holds each item</caption>
        <thead>
          <tr>
            <th scope="col">Item</th>
            <th scope="col">Wording</th>
            <th scope="col">Reverse</th>
            <th scope="col">Column</th>
          </tr>
        </thead>
        <tbody>
          {scale.items.map((it) => (
            <tr key={it.number}>
              <th scope="row">{it.number}</th>
              <td>{it.wording}</td>
              <td>{REVERSE_WORD[it.reverse]}</td>
              <td>
                <select
                  aria-label={`Column for item ${it.number}`}
                  value={mapping[it.number] ?? ''}
                  onChange={(e) => setMapping({ ...mapping, [it.number]: e.target.value })}
                >
                  <option value="">Not in this file</option>
                  {numeric.map((v) => (
                    <option key={v.id} value={v.id} disabled={used.includes(v.id) && mapping[it.number] !== v.id}>
                      {v.name}
                      {v.label ? `: ${v.label}` : ''}
                    </option>
                  ))}
                </select>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <fieldset>
        <legend>Reversed items</legend>
        <label className="check">
          <input type="radio" name="sl-into" checked={opts.reverseInto === 'newVariables'} onChange={() => setOpts({ ...opts, reverseInto: 'newVariables' })} />
          Write each into a new variable named with
          <input
            className="suffix"
            aria-label="Suffix for reversed copies"
            value={opts.suffix}
            disabled={opts.reverseInto !== 'newVariables'}
            onChange={(e) => setOpts({ ...opts, suffix: e.target.value })}
          />
          and keep the answers as given
        </label>
        <label className="check">
          <input type="radio" name="sl-into" checked={opts.reverseInto === 'inPlace'} onChange={() => setOpts({ ...opts, reverseInto: 'inPlace' })} />
          Change the items themselves
        </label>
        {scale.items.some((i) => i.reverse === 'suggested') && (
          <label className="check">
            <input type="checkbox" checked={opts.includeSuggested} onChange={(e) => setOpts({ ...opts, includeSuggested: e.target.checked })} />
            Also reverse the items Prism Survey only suggested reversing
          </label>
        )}
      </fieldset>
      <fieldset>
        <legend>Scores</legend>
        <label className="check">
          <input type="checkbox" checked={opts.scores} onChange={(e) => setOpts({ ...opts, scores: e.target.checked })} />
          Add the scale's scores
        </label>
        <label className="field">
          <span>Share of a score's items that must be answered (percent)</span>
          <input
            inputMode="decimal"
            value={share}
            disabled={!opts.scores}
            onChange={(e) => {
              setShare(e.target.value);
              const x = Number(e.target.value);
              if (x > 0 && x <= 100) setOpts({ ...opts, minAnswered: x / 100 });
            }}
          />
        </label>
      </fieldset>
      <h3>What will be added</h3>
      {planError && <p className="error">{planError}</p>}
      {plan && (
        <>
          <ol>
            {plan.steps.map((s, k) => (
              <li key={k}>
                <Inline text={s.text} />
              </li>
            ))}
          </ol>
          {plan.notes.map((n) => (
            <p key={n} className="warn small">
              {n}
            </p>
          ))}
        </>
      )}
      <div className="row gap">
        <button
          type="button"
          disabled={!plan || busy}
          onClick={async () => {
            setBusy(true);
            setError(null);
            try {
              const out = await call<{ added: string[]; state: State }>('scale.apply', args());
              props.onState(out.state, `Added ${out.added.length} steps from the scale "${scale.title}".`);
              setScale(null);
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
            setScale(null);
            setPath(null);
            setError(null);
          }}
        >
          Cancel
        </button>
      </div>
    </section>
  );
}
