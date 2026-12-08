// The file profile: missing values by variable and by respondent, missingness patterns, values outside declared
// options, duplicate rows and duplicate respondent IDs. Flags mark rows; nothing here removes one.

import { useEffect, useState } from 'react';
import { call, errorText } from './bridge';
import type { FileProfile, State } from './types';

export function ProfileView({ state }: { state: State }) {
  const [p, setP] = useState<FileProfile | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    call<FileProfile>('profile.file').then(setP).catch((e) => setError(errorText(e)));
  }, [state]);
  if (error)
    return (
      <p className="error pad" role="alert">
        {error}
      </p>
    );
  if (!p) return <p className="pad muted">Building the profile…</p>;
  const withMissing = p.variables.filter((v) => v.valid < v.rows);
  const oor = p.variables.filter((v) => v.outOfRange.length > 0);
  return (
    <main className="pad profileview" aria-labelledby="pv-title">
      <h1 id="pv-title">Profile of the current dataset</h1>
      <p>
        {p.rows} rows, {p.variables.length} variables. {withMissing.length} variables have missing values.
      </p>
      <h2>Missing values by variable</h2>
      <div className="tablewrap">
        <table className="compact">
          <caption className="sr-only">Missing values by variable</caption>
          <thead>
            <tr>
              <th scope="col">Variable</th>
              <th scope="col">Valid</th>
              <th scope="col">Declared missing</th>
              <th scope="col">System missing</th>
              <th scope="col">Distinct</th>
            </tr>
          </thead>
          <tbody>
            {p.variables.map((v) => (
              <tr key={v.id}>
                <th scope="row" className="mono">
                  {v.name}
                </th>
                <td>{v.valid}</td>
                <td>{v.declaredMissing || ''}</td>
                <td>{v.systemMissing || ''}</td>
                <td>{v.distinct}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <h2>Missing values by respondent</h2>
      <table className="compact narrow">
        <caption className="sr-only">Rows by number of missing values</caption>
        <thead>
          <tr>
            <th scope="col">Missing values in the row</th>
            <th scope="col">Rows</th>
          </tr>
        </thead>
        <tbody>
          {p.missingPerRow.map(([k, n]) => (
            <tr key={k}>
              <td>{k}</td>
              <td>{n}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {p.patterns.length > 0 && (
        <>
          <h2>Most common missingness patterns</h2>
          <p className="small muted">One mark per variable with missing values, in this order: {p.patternVars.join(', ')}. x is missing (either kind), a dot is answered.</p>
          <table className="compact narrow">
            <thead>
              <tr>
                <th scope="col">Pattern</th>
                <th scope="col">Rows</th>
              </tr>
            </thead>
            <tbody>
              {p.patterns.map((x) => (
                <tr key={x.pattern}>
                  <td className="mono" aria-label={describePattern(x.pattern, p.patternVars)}>
                    {x.pattern || '(none)'}
                  </td>
                  <td>{x.count}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      <h2>Values outside the declared response options</h2>
      {oor.length === 0 ? (
        <p>None found.</p>
      ) : (
        <ul>
          {oor.map((v) => (
            <li key={v.id}>
              <span className="mono">{v.name}</span>: {v.outOfRange.map(([x, n]) => `${x} (${n} rows)`).join(', ')}
            </li>
          ))}
        </ul>
      )}
      <h2>Duplicates</h2>
      {p.duplicateRows.length === 0 ? <p>No two rows are identical.</p> : <p>Identical rows (source row numbers): {p.duplicateRows.map((g) => g.join(' and ')).join('; ')}.</p>}
      {p.duplicateIds.length === 0 ? (
        <p>No identifier repeats.</p>
      ) : (
        <ul>
          {p.duplicateIds.map((d) => (
            <li key={d.variable + d.value}>
              <span className="mono">{d.variable}</span> {d.value} appears in rows {d.rows.join(', ')}
            </li>
          ))}
        </ul>
      )}
      <h2>Possible identifiers</h2>
      <p className="muted">
        Values and column names that may identify a person, for you to review before the data are shared. This is a search for common patterns, not a check that the data are de-identified: finding nothing does not mean
        nothing is there.
      </p>
      {p.identifiers.length === 0 ? (
        <p>None found.</p>
      ) : (
        <table className="compact">
          <caption className="sr-only">Possible identifiers</caption>
          <thead>
            <tr>
              <th scope="col">Variable</th>
              <th scope="col">What</th>
              <th scope="col">Rows</th>
              <th scope="col">Examples (source row)</th>
            </tr>
          </thead>
          <tbody>
            {p.identifiers.map((f) => (
              <tr key={f.var + f.kind}>
                <th scope="row" className="mono">
                  {f.name}
                </th>
                <td>{f.reason.charAt(0).toUpperCase() + f.reason.slice(1)}</td>
                <td>{f.rows}</td>
                <td>{f.examples.length ? f.examples.map((e) => `${e.text} (${e.row})`).join('; ') : <span className="muted">none shown</span>}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </main>
  );
}

function describePattern(p: string, vars: string[]): string {
  const missing = vars.filter((_, i) => p[i] === 'x');
  return missing.length ? `Missing: ${missing.join(', ')}` : 'Nothing missing';
}
