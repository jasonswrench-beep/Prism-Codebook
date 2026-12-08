// Import: a preview of the file (header, sample rows, inferred type and level per column) that the user confirms or
// changes before the project is made. Identifiers stay text; dates are parsed only when the user confirms the format.

import { useState } from 'react';
import { call, errorText, pickFolder } from './bridge';
import type { ColumnGuess, ImportPreview, State } from './types';

interface Choice {
  name: string;
  varType: 'numeric' | 'text' | 'date';
  role: 'normal' | 'identifier';
  level: 'nominal' | 'ordinal' | 'scale';
  dateFormat?: string;
}

export function ImportView(props: { initial: ImportPreview; onCreated: (s: State) => void; onCancel: () => void }) {
  const [p, setP] = useState<ImportPreview>(props.initial);
  const [choices, setChoices] = useState<Choice[]>(props.initial.columns.map(fromGuess));
  const [name, setName] = useState(baseName(props.initial.path));
  const [folder, setFolder] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [opts, setOpts] = useState({ delimiter: p.delimiter ?? '', encoding: p.encoding ?? '', sheet: p.sheet ?? '', headerRow: '1' });

  async function reread() {
    setError(null);
    setBusy(true);
    try {
      const np = await call<ImportPreview>('import.preview', { path: p.path, delimiter: opts.delimiter, encoding: opts.encoding, sheet: opts.sheet, headerRow: Number(opts.headerRow) || 1 });
      setP(np);
      setChoices(np.columns.map(fromGuess));
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function create() {
    setError(null);
    const target = folder || (await pickFolder('Choose an empty folder for the project'));
    if (!target) return;
    setFolder(target);
    for (const c of choices) {
      if (c.varType === 'date' && !c.dateFormat) {
        setError(`Confirm the date format for ${c.name}, or keep it as text.`);
        return;
      }
    }
    setBusy(true);
    try {
      const s = await call<State>('project.create', {
        folder: target,
        name,
        path: p.path,
        delimiter: opts.delimiter,
        encoding: opts.encoding,
        sheet: opts.sheet,
        headerRow: Number(opts.headerRow) || 1,
        columns: choices,
      });
      props.onCreated(s);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const upd = (i: number, c: Partial<Choice>) => setChoices(choices.map((x, k) => (k === i ? { ...x, ...c } : x)));

  return (
    <main className="importview pad" aria-labelledby="imp-title">
      <h1 id="imp-title">Import {baseName(p.path)}</h1>
      <p>
        {p.rows} rows and {p.columns.length} columns, read as {p.format.toUpperCase()}
        {p.encoding ? `, ${p.encoding}` : ''}
        {p.delimiter ? `, separated by ${p.delimiter === '\t' ? 'tabs' : `"${p.delimiter}"`}` : ''}. The original file is copied into the project, stored read-only, and never changed.
      </p>
      {p.notes.map((n) => (
        <p key={n} className="note">
          {n}
        </p>
      ))}
      <fieldset className="row gap wrap">
        <legend>How the file is read</legend>
        {p.format === 'csv' && (
          <>
            <label className="field">
              <span>Separator</span>
              <select value={opts.delimiter} onChange={(e) => setOpts({ ...opts, delimiter: e.target.value })}>
                <option value=",">Comma</option>
                <option value=";">Semicolon</option>
                <option value={'\t'}>Tab</option>
                <option value="|">Bar</option>
              </select>
            </label>
            <label className="field">
              <span>Encoding</span>
              <select value={opts.encoding} onChange={(e) => setOpts({ ...opts, encoding: e.target.value })}>
                {['UTF-8', 'windows-1252', 'ISO-8859-1', 'UTF-16LE', 'UTF-16BE'].map((x) => (
                  <option key={x}>{x}</option>
                ))}
              </select>
            </label>
          </>
        )}
        {p.sheets.length > 0 && (
          <label className="field">
            <span>Sheet</span>
            <select value={opts.sheet} onChange={(e) => setOpts({ ...opts, sheet: e.target.value })}>
              {p.sheets.map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          </label>
        )}
        {p.format !== 'spss' && p.format !== 'stata' && (
          <label className="field">
            <span>Row with the names</span>
            <input value={opts.headerRow} onChange={(e) => setOpts({ ...opts, headerRow: e.target.value })} inputMode="numeric" size={4} />
          </label>
        )}
        {p.format !== 'spss' && p.format !== 'stata' && (
          <button type="button" onClick={reread} disabled={busy}>
            Read again
          </button>
        )}
      </fieldset>
      <div className="tablewrap">
        <table className="compact importtable">
          <caption>Columns: confirm or change the type, level and role of each</caption>
          <thead>
            <tr>
              <th scope="col">Column</th>
              <th scope="col">Label</th>
              <th scope="col">Type</th>
              <th scope="col">Level</th>
              <th scope="col">Identifier</th>
              <th scope="col">Why</th>
              <th scope="col">First values</th>
            </tr>
          </thead>
          <tbody>
            {choices.map((c, i) => {
              const g: ColumnGuess = p.columns[i];
              return (
                <tr key={c.name}>
                  <th scope="row" className="mono">
                    {c.name}
                  </th>
                  <td>{g.label}</td>
                  <td>
                    <select aria-label={`Type of ${c.name}`} value={c.varType} onChange={(e) => upd(i, { varType: e.target.value as Choice['varType'], dateFormat: e.target.value === 'date' ? (c.dateFormat ?? g.dateFormatHint) : undefined })}>
                      <option value="numeric">Numeric</option>
                      <option value="text">Text</option>
                      <option value="date">Date</option>
                    </select>
                    {c.varType === 'date' && (
                      <select aria-label={`Date format of ${c.name}`} value={c.dateFormat ?? ''} onChange={(e) => upd(i, { dateFormat: e.target.value || undefined })}>
                        <option value="">Confirm the format</option>
                        {['YYYY-MM-DD', 'MM/DD/YYYY', 'DD/MM/YYYY', 'DD.MM.YYYY', 'YYYY/MM/DD'].map((f) => (
                          <option key={f}>{f}</option>
                        ))}
                      </select>
                    )}
                  </td>
                  <td>
                    <select aria-label={`Level of ${c.name}`} value={c.level} onChange={(e) => upd(i, { level: e.target.value as Choice['level'] })}>
                      <option value="nominal">Nominal</option>
                      <option value="ordinal">Ordinal</option>
                      <option value="scale">Scale</option>
                    </select>
                  </td>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={`${c.name} identifies respondents`}
                      checked={c.role === 'identifier'}
                      onChange={(e) => upd(i, e.target.checked ? { role: 'identifier', varType: 'text', level: 'nominal' } : { role: 'normal' })}
                    />
                  </td>
                  <td className="small">{g.why}</td>
                  <td className="small mono">{p.sample.slice(0, 4).map((r) => r[i]).filter((x) => x !== '').join(', ')}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <fieldset className="row gap wrap">
        <legend>Project</legend>
        <label className="field">
          <span>Name</span>
          <input value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="field grow">
          <span>Folder (new or empty)</span>
          <input value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="Chosen when you press Create" />
        </label>
        <button type="button" onClick={async () => setFolder((await pickFolder('Choose an empty folder for the project')) ?? folder)}>
          Choose folder
        </button>
      </fieldset>
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
      <div className="row gap">
        <button type="button" className="primary" onClick={create} disabled={busy}>
          Create project
        </button>
        <button type="button" onClick={props.onCancel}>
          Cancel
        </button>
      </div>
    </main>
  );
}

function fromGuess(g: ColumnGuess): Choice {
  return { name: g.name, varType: g.varType, role: g.role, level: g.level, dateFormat: g.varType === 'date' ? g.dateFormatHint : undefined };
}

export function baseName(p: string): string {
  return p.split(/[\\/]/).pop() ?? p;
}
