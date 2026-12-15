// The step builder above the grid: choose a step, fill in its settings, preview what it changes, then apply it with an
// optional note. Every applied step is added to the recipe.

import { useEffect, useMemo, useState } from 'react';
import type { ChangeEvent, ReactNode } from 'react';
import { call, errorText, pickFile } from './bridge';
import { Inline } from './Inline';
import { Icon } from './Icon';
import { EffectList } from './EffectList';
import { BLANK, RANGE, fill, same } from './stepform';
import type { OpenStep, Preview, State, StepKind, Variable } from './types';
import { parsePairs, splitText, toScalar, unescapeText } from './util';

export const KINDS: { type: string; label: string }[] = [
  { type: 'setMissing', label: 'Set missing values' },
  { type: 'markSkipped', label: 'Mark skipped questions' },
  { type: 'reverseCode', label: 'Reverse code' },
  { type: 'scaleScore', label: 'Scale score' },
  { type: 'recode', label: 'Recode values' },
  { type: 'compute', label: 'Compute a variable' },
  { type: 'standardize', label: 'Standardize or center' },
  { type: 'flag', label: 'Flag rows by rule' },
  { type: 'flagSpeed', label: 'Flag fast completion' },
  { type: 'flagStraightline', label: 'Flag identical answers' },
  { type: 'flagAttention', label: 'Flag failed attention check' },
  { type: 'excludeFlagged', label: 'Exclude flagged rows' },
  { type: 'splitMultiple', label: 'Split multiple response' },
  { type: 'stack', label: 'Stack repeated variables into rows' },
  { type: 'unstack', label: 'Unstack rows into variables' },
  { type: 'merge', label: 'Merge columns from another file' },
  { type: 'setValueLabels', label: 'Set value labels' },
  { type: 'setNote', label: 'Write a note' },
  { type: 'setScale', label: 'Set scale membership' },
  { type: 'rename', label: 'Rename' },
  { type: 'relabel', label: 'Relabel' },
  { type: 'setLevel', label: 'Set measurement level' },
  { type: 'toNumeric', label: 'Convert text to numeric' },
  { type: 'toText', label: 'Convert numeric to text' },
];

export function VarPicker(props: {
  label: string;
  vars: Variable[];
  selected: string[];
  onChange: (ids: string[]) => void;
  single?: boolean;
}) {
  const [filter, setFilter] = useState('');
  // A choice the picker does not offer (a text variable when only numeric ones fit) is dropped, never kept out of sight.
  const allowed = props.vars.map((v) => v.id).join(' ');
  useEffect(() => {
    const keep = props.selected.filter((id) => props.vars.some((v) => v.id === id));
    if (keep.length !== props.selected.length) props.onChange(keep);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [allowed, props.selected.join(' ')]);
  const shown =props.vars.filter((v) => (v.name + ' ' + v.label).toLowerCase().includes(filter.toLowerCase()));
  const toggle = (id: string) => {
    if (props.single) props.onChange([id]);
    else props.onChange(props.selected.includes(id) ? props.selected.filter((x) => x !== id) : [...props.selected, id]);
  };
  return (
    <fieldset className="varpicker">
      <legend>
        {props.label} {props.selected.length > 0 && <span className="muted">({props.selected.length} chosen)</span>}
      </legend>
      <input type="search" placeholder="Filter variables" aria-label={`Filter: ${props.label}`} value={filter} onChange={(e) => setFilter(e.target.value)} />
      <div className="varpicker-list" role="group" aria-label={props.label}>
        {shown.map((v) => (
          <label key={v.id} className="varpicker-item">
            <input type={props.single ? 'radio' : 'checkbox'} name={props.single ? props.label : undefined} checked={props.selected.includes(v.id)} onChange={() => toggle(v.id)} />
            <span className="mono">{v.name}</span>
            {v.label && <span className="muted"> {v.label}</span>}
          </label>
        ))}
        {shown.length === 0 && <p className="muted">No variables match.</p>}
      </div>
      {!props.single && (
        <div className="row gap">
          <button type="button" className="link" onClick={() => props.onChange(Array.from(new Set([...props.selected, ...shown.map((v) => v.id)])))}>
            Choose all shown
          </button>
          <button type="button" className="link" onClick={() => props.onChange([])}>
            Clear
          </button>
        </div>
      )}
    </fieldset>
  );
}

interface MergeFileInfo {
  id: string;
  file: string;
  originalPath: string;
  sheet?: string | null;
  rows: number;
  columns: { name: string; type: string; dateHint?: string | null; label: string; sample: string[] }[];
}

const MERGE_TYPES = ['csv', 'tsv', 'txt', 'xlsx', 'sav', 'dta'];

function Field(props: { label: string; children: ReactNode; hint?: string }) {
  return (
    <label className="field">
      <span>{props.label}</span>
      {props.children}
      {props.hint && <small className="muted">{props.hint}</small>}
    </label>
  );
}

/** Reads "1,2 -> 1; 3 -> 2; 4-5 -> 3; sysmis -> 0" into recode rules. */
function parseRules(text: string, forText: boolean): { from: unknown; to: unknown }[] {
  return splitText(text, ';', '\n')
    .filter(Boolean)
    .map((p) => {
      const [l, r] = splitText(p, '->', '→');
      if (r === undefined) throw new Error(`"${p}" needs an arrow, as in 1,2 -> 1`);
      let from: unknown;
      const range = l.match(RANGE);
      if (BLANK.test(l)) from = { match: 'systemMissing' };
      else if (range) from = { match: 'range', lo: Number(range[1]), hi: Number(range[2]) };
      else from = { match: 'values', values: splitText(l, ',').map((s) => toScalar(s, forText)) };
      const to = BLANK.test(r) ? { to: 'systemMissing' } : { to: 'value', value: toScalar(r, forText) };
      return { from, to };
    });
}

/** Adds a step, or with `editing` changes one where it stands. `state` then holds the variables and rows as they are just
 * before that step. */
export function StepBuilder(props: { state: State; selected: string[]; onApplied: (s: State, summary: string) => void; editing?: OpenStep; onCancel?: () => void }) {
  const { state, editing } = props;
  const [start] = useState(() => (editing ? fill(editing.step, state.variables) : null));
  const [type, setType] = useState(editing?.step.type ?? 'setMissing');
  const [vars, setVars] = useState<string[]>(start?.vars ?? props.selected);
  const [f, setF] = useState<Record<string, string>>(start?.f ?? {});
  const [note, setNote] = useState(editing?.note ?? '');
  // The form cannot show everything another project's recipe may hold. Such a step is not edited here, rather than
  // saved with a part changed unseen.
  const [unfit, setUnfit] = useState(false);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Second and third variable lists, for unstacking (identifiers and carried variables).
  const [ids, setIds] = useState<string[]>(start?.ids ?? []);
  const [carry, setCarry] = useState<string[]>(start?.carry ?? []);
  const [mfiles, setMfiles] = useState<MergeFileInfo[]>([]);
  const [mcols, setMcols] = useState<string[]>(start?.mcols ?? []);
  const numeric = state.variables.filter((v) => v.type === 'numeric');
  const flags = numeric.filter((v) => v.valueLabels.some((l) => l.label === 'Flagged'));

  useEffect(() => {
    if (!editing) setVars(props.selected);
  }, [props.selected, editing]);
  useEffect(() => {
    if (!editing || (type === 'merge' && mfiles.length === 0)) return;
    try {
      setUnfit(!same(build(), editing.step));
    } catch {
      setUnfit(true);
    }
    // Checked once, on the settings as they were saved.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mfiles.length > 0]);
  useEffect(() => {
    setPreview(null);
    setError(null);
  }, [type, vars, f, ids, carry, mcols]);
  useEffect(() => {
    if (type === 'merge') call<MergeFileInfo[]>('merge.files').then(setMfiles, () => setMfiles([]));
  }, [type]);
  const mfile = mfiles.find((m) => m.id === (f.mfile ?? mfiles[0]?.id));
  const byName = (n: string) => state.variables.find((v) => v.name.toLowerCase() === n.trim().toLowerCase());

  async function addMergeFile() {
    setError(null);
    try {
      const path = await pickFile('Choose a file to merge', MERGE_TYPES, 'Data file');
      if (!path) return;
      setBusy(true);
      const r = await call<{ file: MergeFileInfo }>('merge.addFile', { path });
      setMfiles([...mfiles, r.file]);
      setF({ ...f, mfile: r.file.id });
      setMcols([]);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const set = (k: string) => (e: ChangeEvent<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>) => setF({ ...f, [k]: e.target.value });
  const v1 = vars[0] ?? '';

  // Suggest a reverse-coding range from the items' scale or value labels.
  const suggested = useMemo(() => {
    const v = state.variables.find((x) => x.id === v1);
    if (!v) return { min: '', max: '' };
    if (v.scale?.min !== undefined && v.scale?.max !== undefined) return { min: String(v.scale.min), max: String(v.scale.max) };
    const codes = new Set(v.missing.codes.map((c) => Number(c.value)));
    const nums = v.valueLabels.map((l) => Number(l.value)).filter((x) => !Number.isNaN(x) && !codes.has(x));
    return nums.length ? { min: String(Math.min(...nums)), max: String(Math.max(...nums)) } : { min: '', max: '' };
  }, [v1, state.variables]);

  // The note a variable has already is shown to be changed, and an empty box removes it.
  const noteText = f.note ?? (state.variables.find((x) => x.id === v1)?.notes ?? []).join('\n');
  const isFlag = ['flag', 'flagSpeed', 'flagStraightline', 'flagAttention'].includes(type);

  const forText = state.variables.find((x) => x.id === v1)?.type === 'text';

  function build(): StepKind {
    const need = (k: string, what: string) => {
      const x = (f[k] ?? '').trim();
      if (!x) throw new Error(`Enter ${what}.`);
      return x;
    };
    const needVars = () => {
      if (vars.length === 0) throw new Error('Choose at least one variable.');
      return vars;
    };
    switch (type) {
      case 'setMissing': {
        const codes = parsePairs(f.codes ?? '', forText).map((p) => ({ value: p.value, meaning: p.label || undefined }));
        const range = f.rangeLo && f.rangeHi ? [Number(f.rangeLo), Number(f.rangeHi)] : undefined;
        return { type, vars: needVars(), codes, range, blank: f.blank === 'valid' ? 'valid' : 'systemMissing' };
      }
      case 'markSkipped':
        return { type, vars: needVars(), reason: need('reason', 'why the questions were skipped'), rule: f.skipAll === 'yes' ? '' : need('rule', 'the rule, or choose every blank') };
      case 'reverseCode':
        return {
          type,
          vars: needVars(),
          min: Number(f.min ?? suggested.min),
          max: Number(f.max ?? suggested.max),
          intoSuffix: f.into === 'new' ? f.suffix || '_r' : undefined,
        };
      case 'scaleScore':
        return { type, name: need('name', 'a name for the score'), label: f.label ?? '', items: needVars(), method: f.method === 'sum' ? 'sum' : 'mean', minAnswered: Number(f.minAnswered ?? vars.length) };
      case 'recode': {
        const into = f.into === 'new' ? { name: need('newName', 'a name for the new variable'), label: f.newLabel ?? '' } : undefined;
        const labels = f.labels?.trim() ? parsePairs(f.labels, forText) : undefined;
        return { type, var: needVars()[0], rules: parseRules(need('rules', 'the recode rules'), forText), otherwise: f.otherwise === 'systemMissing' ? 'systemMissing' : 'copy', into, labels };
      }
      case 'compute':
        return { type, name: need('name', 'a name'), label: f.label ?? '', formula: need('formula', 'a formula') };
      case 'standardize':
        return { type, var: needVars()[0], method: f.method === 'center' ? 'center' : 'z', name: need('name', 'a name for the new variable') };
      case 'flag':
        return { type, name: need('name', 'a name for the flag'), label: f.label ?? '', rule: need('rule', 'a rule') };
      case 'flagSpeed': {
        const cut = need('cutoff', 'the cutoff');
        const byMedian = (f.cutBy ?? 'median') === 'median';
        const x = Number(byMedian ? cut.replace('%', '') : cut) / (byMedian && cut.includes('%') ? 100 : 1);
        if (!Number.isFinite(x)) throw new Error('The cutoff must be a number.');
        return { type, name: need('name', 'a name for the flag'), label: f.label ?? '', var: needVars()[0], ...(byMedian ? { belowMedianFraction: x } : { belowSeconds: x }) };
      }
      case 'flagStraightline':
        return { type, name: need('name', 'a name for the flag'), label: f.label ?? '', items: needVars(), minAnswered: Number(f.minAnswered ?? vars.length) };
      case 'flagAttention':
        return {
          type,
          name: need('name', 'a name for the flag'),
          label: f.label ?? '',
          var: needVars()[0],
          correct: splitText(need('correct', 'the correct answer'), ';', ',').map((x) => toScalar(x, forText)).filter((x) => x !== ''),
          missingFails: f.missingFails === 'yes',
        };
      case 'excludeFlagged':
        return { type, flag: need('flag', 'the flag variable') };
      case 'splitMultiple':
        return { type, var: needVars()[0], separator: f.separator || ';', prefix: need('prefix', 'a name prefix'), options: splitText(need('options', 'the options'), ';', '\n').map(unescapeText).filter(Boolean) };
      case 'stack': {
        const groups = [{ name: need('name', 'a name for the stacked variable'), label: f.label ?? '', vars: needVars() }];
        for (const line of (f.groups ?? '').split('\n').map((l) => l.trim()).filter(Boolean)) {
          const [name, list] = line.split('=').map((x) => (x ?? '').trim());
          if (!name || !list) throw new Error(`"${line}" needs a name, an equals sign and the variables, as in pay = pay_1, pay_2`);
          groups.push({
            name,
            label: (editing?.step.groups as { name: string; label?: string }[] | undefined)?.find((g) => g.name === name)?.label ?? '',
            vars: list.split(',').map((n) => {
              const v = byName(n);
              if (!v) throw new Error(`There is no variable named ${n.trim()}.`);
              return v.id;
            }),
          });
        }
        const values = splitText(f.indexValues ?? vars.map((_, i) => i + 1).join('; '), ';', ',').map((x) => toScalar(x, true)).filter((x) => x !== '');
        return { type, groups, indexName: need('indexName', 'a name for the index variable'), indexLabel: f.indexLabel ?? '', indexValues: values };
      }
      case 'unstack': {
        if (ids.length === 0) throw new Error('Choose the variables that identify a respondent.');
        const shown = (f.levels ?? indexLevels).trim();
        if (!shown) throw new Error('Enter the index values to make columns for.');
        const levels = splitText(shown, ';', ',').map((x) => toScalar(x, indexVar?.type === 'text')).filter((x) => x !== '');
        return { type, ids, index: need('index', 'the index variable'), levels, values: needVars(), carry };
      }
      case 'merge': {
        if (!mfile) throw new Error('Add a file to merge first.');
        const keys = [{ var: need('kvar', 'the key variable in this data'), column: need('kcol', 'the key column in the file') }];
        if (f.kvar2 && f.kcol2) keys.push({ var: f.kvar2, column: f.kcol2 });
        if (mcols.length === 0) throw new Error('Choose at least one column to bring in.');
        const was = editing?.step.file === mfile.id ? (editing.step.columns as { column: string }[]) : [];
        const columns = mcols.map((c) => {
          // A column already brought in keeps its name and type.
          const kept = was.find((x) => x.column === c);
          if (kept) return kept;
          const info = mfile.columns.find((x) => x.name === c);
          const dateFormat = info?.dateHint ?? undefined;
          return { column: c, name: c, varType: dateFormat ? 'date' : info?.type === 'numeric' ? 'numeric' : 'text', dateFormat };
        });
        return { type, file: mfile.id, fileName: mfile.file, keys, columns, flagName: f.flagName || 'no_match', allowRepeats: f.allowRepeats === 'yes' };
      }
      case 'setValueLabels':
        return { type, vars: needVars(), labels: parsePairs(f.labels ?? '', forText) };
      case 'setScale':
        return { type, vars: needVars(), scale: need('scale', 'the scale name'), min: f.min ? Number(f.min) : undefined, max: f.max ? Number(f.max) : undefined };
      case 'rename':
        return { type, var: needVars()[0], name: need('name', 'the new name') };
      case 'relabel':
        return { type, var: needVars()[0], label: f.label ?? '' };
      case 'setNote':
        return { type, var: needVars()[0], note: noteText };
      case 'setLevel':
        return { type, vars: needVars(), level: f.level || 'nominal' };
      case 'toNumeric':
        return { type, var: needVars()[0], unparsable: f.unparsable === 'missing' ? 'missing' : 'stop' };
      case 'toText':
        return { type, var: needVars()[0] };
    }
    throw new Error('Choose a step.');
  }

  async function doPreview() {
    setError(null);
    try {
      const step = build();
      setBusy(true);
      setPreview(await call<Preview>('step.preview', editing ? { id: editing.id, step, note } : { step }));
    } catch (e) {
      setError(e instanceof Error ? e.message : errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function apply() {
    setError(null);
    try {
      const step = build();
      setBusy(true);
      if (editing) {
        const e = await call<{ state: State }>('step.edit', { id: editing.id, step, note });
        props.onApplied(e.state, `Changed step ${editing.id}.`);
        return;
      }
      const r = await call<{ state: State; outcome: { summary: string } }>('step.apply', { step, note });
      setPreview(null);
      setNote('');
      setF({});
      if (isFlag && f.exclude === 'yes') {
        // The flag stays its own step; leaving the rows out is the next one, so either can be changed or undone alone.
        props.onApplied(r.state, r.outcome.summary);
        const flag = r.state.variables[r.state.variables.length - 1];
        const x = await call<{ state: State; outcome: { summary: string } }>('step.apply', { step: { type: 'excludeFlagged', flag: flag.id }, note });
        props.onApplied(x.state, `${r.outcome.summary} ${x.outcome.summary}`);
        return;
      }
      props.onApplied(r.state, r.outcome.summary);
    } catch (e) {
      setError(e instanceof Error ? e.message : errorText(e));
    } finally {
      setBusy(false);
    }
  }

  const single = ['recode', 'standardize', 'splitMultiple', 'rename', 'relabel', 'setNote', 'toNumeric', 'toText', 'flagSpeed', 'flagAttention'].includes(type);
  const pickerVars = ['reverseCode', 'scaleScore', 'standardize', 'toText', 'flagSpeed', 'flagStraightline'].includes(type) ? numeric : type === 'toNumeric' ? state.variables.filter((v) => v.type === 'text') : state.variables;
  const usesVars = !['compute', 'flag', 'excludeFlagged', 'merge'].includes(type);
  const pickerLabel = type === 'stack' ? 'Variables to stack, in position order' : type === 'unstack' ? 'Variables to spread into columns' : single ? 'Variable' : 'Variables';
  const indexVar = state.variables.find((v) => v.id === f.index);
  const indexLevels = indexVar ? indexVar.valueLabels.filter((l) => !indexVar.missing.codes.some((c) => String(c.value) === String(l.value))).map((l) => String(l.value)).join('; ') : '';

  return (
    <section className={`stepbuilder${editing ? ' editing' : ''}`} aria-labelledby="sb-title">
      <div className="row gap wrap">
        <h2 id="sb-title" className="h-inline">
          {editing ? `Change step ${editing.id}` : 'Add a step'}
        </h2>
        {!editing && <label className="row gap">
          <span className="sr-only">Step</span>
          <select value={type} onChange={(e) => setType(e.target.value)}>
            {KINDS.map((k) => (
              <option key={k.type} value={k.type}>
                {k.label}
              </option>
            ))}
          </select>
        </label>}
        <span className="muted">{editing ? 'Variables are shown as they are just before this step.' : `Step ${state.recipe.nextStep}.`} Previewing changes nothing.</span>
      </div>
      <div className="sb-body">
        {usesVars && <VarPicker label={pickerLabel} vars={pickerVars} selected={single ? vars.slice(0, 1) : vars} onChange={setVars} single={single} />}
        <div className="sb-fields">
          {type === 'setMissing' && (
            <>
              <Field label="Missing codes" hint="value = meaning; separate with semicolons. Leave empty to declare none.">
                <input value={f.codes ?? ''} onChange={set('codes')} placeholder="99 = Prefer not to answer; 98 = Don't know" />
              </Field>
              <div className="row gap">
                <Field label="Missing range from">
                  <input value={f.rangeLo ?? ''} onChange={set('rangeLo')} inputMode="decimal" size={6} />
                </Field>
                <Field label="to">
                  <input value={f.rangeHi ?? ''} onChange={set('rangeHi')} inputMode="decimal" size={6} />
                </Field>
              </div>
              <Field label="Blank cells">
                <select value={f.blank ?? 'systemMissing'} onChange={set('blank')}>
                  <option value="systemMissing">System missing</option>
                  <option value="valid">A valid, empty answer (text only)</option>
                </select>
              </Field>
            </>
          )}
          {type === 'markSkipped' && (
            <>
              <p className="muted small">Blanks keep no value and stay out of calculations; this records why they are blank. Answers are never changed.</p>
              <Field label="Reason">
                <input value={f.reason ?? ''} onChange={set('reason')} placeholder="Not asked: respondent is not employed" />
              </Field>
              <Field label="Which blanks">
                <select value={f.skipAll ?? 'no'} onChange={set('skipAll')}>
                  <option value="no">Blanks in rows where a rule is true</option>
                  <option value="yes">Every blank that has no reason yet</option>
                </select>
              </Field>
              {f.skipAll !== 'yes' && (
                <Field label="Skipped where" hint="Use variable names; names with spaces go in `backticks`. A row where the rule cannot be decided is not marked. value(x) reads a declared code.">
                  <input className="mono" value={f.rule ?? ''} onChange={set('rule')} placeholder="employed == 2" />
                </Field>
              )}
            </>
          )}
          {type === 'reverseCode' && (
            <>
              <div className="row gap">
                <Field label="Scale minimum">
                  <input value={f.min ?? suggested.min} onChange={set('min')} inputMode="decimal" size={5} />
                </Field>
                <Field label="Scale maximum">
                  <input value={f.max ?? suggested.max} onChange={set('max')} inputMode="decimal" size={5} />
                </Field>
              </div>
              <Field label="Write the result">
                <select value={f.into ?? 'same'} onChange={set('into')}>
                  <option value="same">Into the same variable</option>
                  <option value="new">Into new variables</option>
                </select>
              </Field>
              {f.into === 'new' && (
                <Field label="Name suffix">
                  <input value={f.suffix ?? '_r'} onChange={set('suffix')} size={6} />
                </Field>
              )}
            </>
          )}
          {type === 'scaleScore' && (
            <>
              <Field label="Score name">
                <input value={f.name ?? ''} onChange={set('name')} />
              </Field>
              <Field label="Label">
                <input value={f.label ?? ''} onChange={set('label')} />
              </Field>
              <Field label="Method">
                <select value={f.method ?? 'mean'} onChange={set('method')}>
                  <option value="mean">Mean of answered items</option>
                  <option value="sum">Sum of answered items</option>
                </select>
              </Field>
              <Field label="Fewest answered items" hint={`Out of ${vars.length}. Declared missing codes and blanks do not count as answers.`}>
                <input value={f.minAnswered ?? String(vars.length || '')} onChange={set('minAnswered')} inputMode="numeric" size={4} />
              </Field>
            </>
          )}
          {type === 'recode' && (
            <>
              <Field label="Rules" hint="old -> new; separate with semicolons. Ranges: 4-5 -> 3. Blanks: sysmis -> 0.">
                <textarea value={f.rules ?? ''} onChange={set('rules')} rows={3} placeholder="1,2 -> 1; 3 -> 2; 4-5 -> 3" />
              </Field>
              <Field label="Values no rule matches">
                <select value={f.otherwise ?? 'copy'} onChange={set('otherwise')}>
                  <option value="copy">Keep them</option>
                  <option value="systemMissing">Make them system missing</option>
                </select>
              </Field>
              <Field label="Write the result">
                <select value={f.into ?? 'same'} onChange={set('into')}>
                  <option value="same">Into the same variable</option>
                  <option value="new">Into a new variable</option>
                </select>
              </Field>
              {f.into === 'new' && (
                <>
                  <Field label="New name">
                    <input value={f.newName ?? ''} onChange={set('newName')} />
                  </Field>
                  <Field label="New label">
                    <input value={f.newLabel ?? ''} onChange={set('newLabel')} />
                  </Field>
                </>
              )}
              <Field label="Value labels for the result (optional)">
                <input value={f.labels ?? ''} onChange={set('labels')} placeholder="1 = Low; 2 = Middle; 3 = High" />
              </Field>
            </>
          )}
          {(type === 'compute' || type === 'flag') && (
            <>
              <Field label="Name">
                <input value={f.name ?? ''} onChange={set('name')} />
              </Field>
              <Field label="Label">
                <input value={f.label ?? ''} onChange={set('label')} />
              </Field>
              <Field
                label={type === 'compute' ? 'Formula' : 'Flag rows where'}
                hint="Use variable names; names with spaces go in `backticks`. Functions: mean, sum, min, max, nvalid, abs, sqrt, ln, round, if, missing, value. Missing values (either kind) make the result missing; value(x) reads a declared code."
              >
                <input className="mono" value={type === 'compute' ? (f.formula ?? '') : (f.rule ?? '')} onChange={set(type === 'compute' ? 'formula' : 'rule')} placeholder={type === 'compute' ? 'mean(trust_1, trust_2) * 2' : 'duration_sec < 120'} />
              </Field>
            </>
          )}
          {(type === 'flagSpeed' || type === 'flagStraightline' || type === 'flagAttention') && (
            <>
              <p className="muted small">A flag marks rows with 1 in a new variable and never removes them. Exclude them later with its own step.</p>
              <Field label="Flag name">
                <input value={f.name ?? ''} onChange={set('name')} placeholder={type === 'flagSpeed' ? 'fast' : type === 'flagStraightline' ? 'straightlined' : 'failed_attention'} />
              </Field>
              <Field label="Label">
                <input value={f.label ?? ''} onChange={set('label')} />
              </Field>
            </>
          )}
          {type === 'setNote' && (
            <Field label="Note" hint="Goes into the dictionary and the codebook. Each line is a note of its own; an empty box removes them.">
              <textarea value={noteText} onChange={set('note')} rows={3} />
            </Field>
          )}
          {type === 'flagSpeed' && (
            <div className="row gap wrap">
              <Field label="Cutoff by">
                <select value={f.cutBy ?? 'median'} onChange={set('cutBy')}>
                  <option value="median">A fraction of the median duration</option>
                  <option value="seconds">Seconds</option>
                </select>
              </Field>
              <Field label={(f.cutBy ?? 'median') === 'median' ? 'Fraction of the median' : 'Seconds'} hint={(f.cutBy ?? 'median') === 'median' ? 'Such as 0.3 or 30%. The median is taken again on each new wave.' : 'Rows faster than this are flagged.'}>
                <input value={f.cutoff ?? ''} onChange={set('cutoff')} inputMode="decimal" size={6} placeholder={(f.cutBy ?? 'median') === 'median' ? '0.3' : '120'} />
              </Field>
            </div>
          )}
          {type === 'flagStraightline' && (
            <Field label="Fewest answered items" hint={`Out of ${vars.length}. Rows that answered fewer are not flagged.`}>
              <input value={f.minAnswered ?? String(vars.length || '')} onChange={set('minAnswered')} inputMode="numeric" size={4} />
            </Field>
          )}
          {type === 'flagAttention' && (
            <>
              <Field label="Correct answers" hint="Separate several with semicolons.">
                <input value={f.correct ?? ''} onChange={set('correct')} size={10} />
              </Field>
              <Field label="A missing answer">
                <select value={f.missingFails ?? 'no'} onChange={set('missingFails')}>
                  <option value="no">Is not flagged</option>
                  <option value="yes">Counts as a failed check</option>
                </select>
              </Field>
            </>
          )}
          {isFlag && !editing && (
            <label className="check">
              <input type="checkbox" checked={f.exclude === 'yes'} onChange={(e) => setF({ ...f, exclude: e.target.checked ? 'yes' : 'no' })} />
              Then exclude the flagged rows, as a second step
            </label>
          )}
          {type === 'standardize' && (
            <>
              <Field label="Method">
                <select value={f.method ?? 'z'} onChange={set('method')}>
                  <option value="z">z-score (mean 0, standard deviation 1)</option>
                  <option value="center">Center (subtract the mean)</option>
                </select>
              </Field>
              <Field label="New name">
                <input value={f.name ?? ''} onChange={set('name')} />
              </Field>
            </>
          )}
          {type === 'excludeFlagged' && (
            <Field label="Flag variable" hint="Rows marked 1 leave this dataset version. The source keeps every row.">
              <select value={f.flag ?? ''} onChange={set('flag')}>
                <option value="">Choose a flag</option>
                {flags.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.name}
                  </option>
                ))}
              </select>
            </Field>
          )}
          {type === 'splitMultiple' && (
            <>
              <Field label="Separator">
                <input value={f.separator ?? ';'} onChange={set('separator')} size={3} />
              </Field>
              <Field label="Options" hint="One per line or separated by semicolons, in the order the indicators should take.">
                <textarea value={f.options ?? ''} onChange={set('options')} rows={3} />
              </Field>
              <Field label="Name prefix" hint="Indicators are named prefix1, prefix2, ...">
                <input value={f.prefix ?? ''} onChange={set('prefix')} />
              </Field>
            </>
          )}
          {type === 'stack' && (
            <>
              <p className="muted small">
                Each row becomes one row per position. Other variables repeat on every new row, and the source row number stays with each row.
                {vars.length > 0 && ` Order: ${vars.map((id) => state.variables.find((v) => v.id === id)?.name ?? id).join(', ')}.`}
              </p>
              <Field label="Stacked variable name">
                <input value={f.name ?? ''} onChange={set('name')} placeholder="sat" />
              </Field>
              <Field label="Label">
                <input value={f.label ?? ''} onChange={set('label')} />
              </Field>
              <Field label="More groups (optional)" hint="One per line: name = variables in the same position order, as in pay = pay_1, pay_2, pay_3.">
                <textarea value={f.groups ?? ''} onChange={set('groups')} rows={2} />
              </Field>
              <div className="row gap wrap">
                <Field label="Index variable name">
                  <input value={f.indexName ?? ''} onChange={set('indexName')} placeholder="wave" />
                </Field>
                <Field label="Index values" hint="One per position, separated by semicolons.">
                  <input value={f.indexValues ?? vars.map((_, i) => i + 1).join('; ')} onChange={set('indexValues')} />
                </Field>
              </div>
            </>
          )}
          {type === 'unstack' && (
            <>
              <p className="muted small">One row for each respondent, with one new variable per value of the index. Variables that are neither identifiers nor carried are left out, and the preview names them.</p>
              <VarPicker label="Variables that identify a respondent" vars={state.variables} selected={ids} onChange={setIds} />
              <Field label="Index variable">
                <select value={f.index ?? ''} onChange={set('index')}>
                  <option value="">Choose the index</option>
                  {state.variables.map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.name}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label="Index values to make columns for" hint="Separated by semicolons. Every row's index must be one of them.">
                <input value={f.levels ?? indexLevels} onChange={set('levels')} placeholder="1; 2; 3" />
              </Field>
              <VarPicker label="Variables to carry (one value per respondent)" vars={state.variables} selected={carry} onChange={setCarry} />
            </>
          )}
          {type === 'merge' && (
            <>
              <p className="muted small">Brings columns in from another file, matching rows on a key. Every row is kept; rows that find no match are flagged. The file is copied into the project and never changed.</p>
              <div className="row gap wrap">
                <Field label="File to merge">
                  <select value={mfile?.id ?? ''} onChange={(e) => { setF({ ...f, mfile: e.target.value }); setMcols([]); }}>
                    {mfiles.length === 0 && <option value="">None added yet</option>}
                    {mfiles.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.file} ({m.rows} rows)
                      </option>
                    ))}
                  </select>
                </Field>
                <button type="button" onClick={addMergeFile} disabled={busy}>
                  Add a file...
                </button>
              </div>
              {mfile && (
                <>
                  {[['kvar', 'kcol', 'Match rows on'], ['kvar2', 'kcol2', 'And on (optional)']].map(([kv, kc, lab]) => (
                    <div className="row gap wrap" key={kv}>
                      <Field label={`${lab}: variable here`}>
                        <select value={f[kv] ?? ''} onChange={set(kv)}>
                          <option value="">Choose</option>
                          {state.variables.map((v) => (
                            <option key={v.id} value={v.id}>
                              {v.name}
                            </option>
                          ))}
                        </select>
                      </Field>
                      <Field label="column in the file">
                        <select value={f[kc] ?? ''} onChange={set(kc)}>
                          <option value="">Choose</option>
                          {mfile.columns.map((c) => (
                            <option key={c.name} value={c.name}>
                              {c.name}
                            </option>
                          ))}
                        </select>
                      </Field>
                    </div>
                  ))}
                  <fieldset className="varpicker">
                    <legend>Columns to bring in</legend>
                    <div className="varpicker-list" role="group" aria-label="Columns to bring in">
                      {mfile.columns
                        .filter((c) => c.name !== f.kcol && c.name !== f.kcol2)
                        .map((c) => (
                          <label key={c.name} className="varpicker-item">
                            <input type="checkbox" checked={mcols.includes(c.name)} onChange={() => setMcols(mcols.includes(c.name) ? mcols.filter((x) => x !== c.name) : [...mcols, c.name])} />
                            <span className="mono">{c.name}</span>
                            <span className="muted">
                              {' '}
                              {c.dateHint ? `date (${c.dateHint})` : c.type}; {c.sample.filter(Boolean).slice(0, 3).join(', ')}
                            </span>
                          </label>
                        ))}
                    </div>
                  </fieldset>
                  <Field label="Flag for rows without a match">
                    <input value={f.flagName ?? 'no_match'} onChange={set('flagName')} />
                  </Field>
                  <Field label="A key that appears more than once in the file">
                    <select value={f.allowRepeats ?? 'no'} onChange={set('allowRepeats')}>
                      <option value="no">Stops the step</option>
                      <option value="yes">Repeats the row once for each match</option>
                    </select>
                  </Field>
                </>
              )}
            </>
          )}
          {type === 'setValueLabels' && (
            <Field label="Value labels" hint="value = label; separate with semicolons. Replaces the current labels.">
              <textarea value={f.labels ?? ''} onChange={set('labels')} rows={3} placeholder="1 = Strongly disagree; 2 = Disagree; 3 = Neither; 4 = Agree; 5 = Strongly agree; 99 = Prefer not to answer" />
            </Field>
          )}
          {type === 'setScale' && (
            <>
              <Field label="Scale name">
                <input value={f.scale ?? ''} onChange={set('scale')} />
              </Field>
              <div className="row gap">
                <Field label="Response minimum">
                  <input value={f.min ?? ''} onChange={set('min')} size={5} />
                </Field>
                <Field label="Response maximum">
                  <input value={f.max ?? ''} onChange={set('max')} size={5} />
                </Field>
              </div>
            </>
          )}
          {type === 'rename' && (
            <Field label="New name">
              <input value={f.name ?? ''} onChange={set('name')} />
            </Field>
          )}
          {type === 'relabel' && (
            <Field label="New label">
              <input value={f.label ?? ''} onChange={set('label')} />
            </Field>
          )}
          {type === 'setLevel' && (
            <Field label="Level">
              <select value={f.level ?? 'nominal'} onChange={set('level')}>
                <option value="nominal">Nominal</option>
                <option value="ordinal">Ordinal</option>
                <option value="scale">Scale</option>
              </select>
            </Field>
          )}
          {type === 'toNumeric' && (
            <Field label="Values that are not numbers">
              <select value={f.unparsable ?? 'stop'} onChange={set('unparsable')}>
                <option value="stop">Stop and show them</option>
                <option value="missing">Make them system missing</option>
              </select>
            </Field>
          )}
          <Field label="Note for the recipe (optional)">
            <input value={note} onChange={(e) => setNote(e.target.value)} placeholder="Why this step was taken" />
          </Field>
          {unfit && (
            <p className="warn" role="alert">
              <Icon name="status-warn" /> This form cannot show every setting of this step, so it cannot be changed here. To change it, remove it, add it again and move it to its place.
            </p>
          )}
          {editing?.status.state === 'skipped' && <p className="warn">This step is skipped now. Saving it makes it run again.</p>}
          <div className="row gap">
            <button type="button" onClick={doPreview} disabled={busy || unfit}>
              <Icon name="preview" />
              Preview
            </button>
            <button type="button" className="primary" onClick={apply} disabled={busy || unfit || !preview?.ok}>
              <Icon name="apply" />
              {editing ? 'Save the change' : `Apply step ${state.recipe.nextStep}`}
            </button>
            {editing && (
              <button type="button" className="link" onClick={props.onCancel}>
                Cancel
              </button>
            )}
          </div>
          {error && (
            <p className="error" role="alert">
              <Icon name="status-error" /> {error}
            </p>
          )}
        </div>
        {preview && <PreviewPanel p={preview} rows={state.rows} editing={!!editing} />}
      </div>
    </section>
  );
}

function PreviewPanel({ p, rows, editing }: { p: Preview; rows: number; editing: boolean }) {
  if (!p.ok)
    return (
      <div className="preview blocked" role="status">
        <h3 className="with-icon error">
          <Icon name="status-error" />
          {editing ? 'This change cannot be made' : 'This step cannot be applied'}
        </h3>
        <p className="error">{p.error}</p>
        <p className="muted small">Your data and recipe are unchanged.</p>
      </div>
    );
  return (
    <div className="preview" role="status" aria-live="polite">
      {p.effect && (
        <>
          <h3>The final data</h3>
          <EffectList e={p.effect} />
        </>
      )}
      <h3>{editing ? 'This step on its own' : 'Preview'}</h3>
      <p><Inline text={p.outcome?.summary} /></p>
      <ul className="facts">
        {(p.rowsAfter === rows || p.rowsAffected > 0 || p.changedValues > 0) && (
          <>
            <li>{p.rowsAffected} rows affected</li>
            <li>{p.changedValues} values changed</li>
          </>
        )}
        {p.rowsRemoved > 0 && <li>{p.rowsRemoved} rows leave this dataset version</li>}
        {p.rowsAfter !== rows && <li>{rows} rows become {p.rowsAfter}</li>}
        {p.newVariables.length > 0 && <li>New: {p.newVariables.join(', ')}</li>}
      </ul>
      {p.warnings.map((w) => (
        <p key={w} className="warn">
          <Icon name="status-warn" /> {w}
        </p>
      ))}
      {p.samples.length > 0 && (
        <table className="compact">
          <caption>Sample of values before and after</caption>
          <thead>
            <tr>
              <th scope="col">Row</th>
              <th scope="col">Variable</th>
              <th scope="col">Before</th>
              <th scope="col">After</th>
            </tr>
          </thead>
          <tbody>
            {p.samples.map((s, i) => (
              <tr key={i}>
                <td>{s.row}</td>
                <td className="mono">{s.variable}</td>
                <td>{s.before === '' ? <span className="muted">blank</span> : s.before}</td>
                <td>{s.after === '' ? <span className="muted">blank</span> : s.after}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
