// The file profile: missing values by variable and by respondent, missingness patterns, values outside declared
// options, duplicate rows and duplicate respondent IDs. Flags mark rows; nothing here removes one.

import { useEffect, useState } from 'react';
import { call, errorText } from './bridge';
import type { FileProfile, State, VarProfile } from './types';
import { Icon } from './Icon';
import { fmt } from './util';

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
  const findings = oor.length + p.duplicateRows.length + p.duplicateIds.length + p.identifiers.length;
  const parts = [
    oor.length && `${count(oor.length, 'variable', 'variables')} with values outside the declared options`,
    p.duplicateRows.length && count(p.duplicateRows.length, 'group of identical rows', 'groups of identical rows'),
    p.duplicateIds.length && count(p.duplicateIds.length, 'repeated identifier', 'repeated identifiers'),
    p.identifiers.length && count(p.identifiers.length, 'possible identifier', 'possible identifiers'),
  ].filter(Boolean);
  return (
    <main className="view profileview" aria-labelledby="pv-title">
      <div className="viewhead">
        <div>
          <h1 id="pv-title">Profile</h1>
          <p className="muted">Check completeness, distributions and unusual values in the current dataset.</p>
        </div>
      </div>
      <dl className="stats">
        <div className="stat">
          <dt>Rows</dt>
          <dd>{p.rows}</dd>
        </div>
        <div className="stat">
          <dt>Variables</dt>
          <dd>{p.variables.length}</dd>
        </div>
        <div className="stat">
          <dt>With missing values</dt>
          <dd>{withMissing.length}</dd>
        </div>
        <div className="stat">
          <dt>Findings to review</dt>
          <dd>{findings}</dd>
        </div>
      </dl>
      {findings > 0 ? (
        <div className="banner warn">
          <Icon name="status-warn" />
          <div>
            <strong>Review {findings === 1 ? 'one finding' : `${findings} findings`} before exporting.</strong>
            <p>{parts.join('; ')}. Each is listed below; nothing here changes the data.</p>
          </div>
        </div>
      ) : (
        <div className="banner ok">
          <Icon name="status-ok" />
          <div>
            <strong>Nothing to review.</strong>
            <p>No values outside the declared options, no repeated rows or identifiers, and no possible identifiers were found.</p>
          </div>
        </div>
      )}
      <div className="tablewrap">
        <table className="datatable" aria-labelledby="pv-vars">
          <caption id="pv-vars" className="sr-only">
            Every variable: valid, declared missing and empty values, mean, SD, range and a check
          </caption>
          <thead>
            <tr>
              <th scope="col">Variable</th>
              <th scope="col" className="num">Valid</th>
              <th scope="col" className="num">Decl.</th>
              <th scope="col" className="num">Empty</th>
              <th scope="col" className="num">Distinct</th>
              <th scope="col" className="num">Mean</th>
              <th scope="col" className="num">SD</th>
              <th scope="col" className="num">Range</th>
              <th scope="col">Distribution</th>
              <th scope="col">Check</th>
            </tr>
          </thead>
          <tbody>
            {p.variables.map((v) => {
              const c = check(v);
              return (
                <tr key={v.id}>
                  <th scope="row" className="mono">
                    {v.name}
                  </th>
                  <td className="num">{v.valid}</td>
                  <td className="num">{v.declaredMissing}</td>
                  <td className="num">{v.systemMissing}</td>
                  <td className="num">{v.distinct}</td>
                  <td className="num">{v.summary ? fmt(v.summary.mean, 2) : 'n/a'}</td>
                  <td className="num">{v.summary?.sd != null ? fmt(v.summary.sd, 2) : 'n/a'}</td>
                  <td className="num">{v.summary ? `${fmt(v.summary.min, 2)} to ${fmt(v.summary.max, 2)}` : 'n/a'}</td>
                  <td>
                    <Spark v={v} />
                  </td>
                  <td>
                    <span className={`with-icon ${c.warn ? 'warn-text' : 'ok-text'}`}>
                      <Icon name={c.warn ? 'status-warn' : 'status-ok'} />
                      {c.text}
                    </span>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <p className="small muted">Sample SD. Declared missing and empty values are left out of the mean, SD and range. The distribution is drawn from the counts of up to twelve valid values; the Data tab lists them in full.</p>
      <h2>Missing values by respondent</h2>
      <table className="datatable narrow">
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
          <table className="datatable narrow">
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
        <table className="datatable">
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

function check(v: VarProfile): { text: string; warn: boolean } {
  if (v.outOfRange.length) return { text: 'Outside the options', warn: true };
  if (v.declaredMissing && v.systemMissing) return { text: 'Declared and empty', warn: true };
  if (v.declaredMissing) return { text: 'Declared missing', warn: true };
  if (v.systemMissing && v.missingReasons.reduce((n, x) => n + x[1], 0) === v.systemMissing) return { text: 'Empty, reasons known', warn: false };
  if (v.systemMissing) return { text: 'Empty values', warn: true };
  return { text: 'Complete', warn: false };
}

/** A small bar chart of the valid values' counts; decorative, since the counts are in the Data tab and its text alternative. */
function Spark({ v }: { v: VarProfile }) {
  const valid = v.freqs.filter((f) => f.kind === 'valid');
  if (valid.length === 0 || valid.length > 12) return <span className="muted small">{valid.length > 12 ? `${v.distinct} values` : 'none'}</span>;
  const max = Math.max(...valid.map((f) => f.count));
  return (
    <span className="spark" role="img" aria-label={v.chartText}>
      {valid.map((f) => (
        <span key={f.value} style={{ height: `${Math.max(2, (f.count / max) * 16)}px` }} />
      ))}
    </span>
  );
}

function describePattern(p: string, vars: string[]): string {
  const missing = vars.filter((_, i) => p[i] === 'x');
  return missing.length ? `Missing: ${missing.join(', ')}` : 'Nothing missing';
}

function count(n: number, one: string, many: string) {
  return `${n} ${n === 1 ? one : many}`;
}
