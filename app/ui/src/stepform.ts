// Reads a saved step back into the step builder's fields, so it can be edited where it stands. The text in a field reads
// back to the same settings; `same` checks that before anything is edited.

import type { Scalar, StepKind, Variable } from './types';
import { escapeText, pairsField } from './util';

export interface Filled {
  vars: string[];
  f: Record<string, string>;
  ids: string[];
  carry: string[];
  mcols: string[];
}

export const RANGE = /^(-?[\d.]+)\s*(?:to|-)\s*(-?[\d.]+)$/;
export const BLANK = /^(sysmis|system missing|blank)/i;

interface Rule {
  from: { match: 'values'; values: Scalar[] } | { match: 'range'; lo: number; hi: number } | { match: 'systemMissing' };
  to: { to: 'value'; value: Scalar } | { to: 'systemMissing' };
}

function ruleValue(v: Scalar): string {
  if (typeof v === 'number') return String(v);
  const t = escapeText(v, /[\\;,\n→]|->/g);
  return RANGE.test(v) || BLANK.test(v) ? `\\${t}` : t;
}

export function rulesField(rules: Rule[]): string {
  return rules
    .map((r) => {
      const from = r.from.match === 'values' ? r.from.values.map(ruleValue).join(', ') : r.from.match === 'range' ? `${r.from.lo} to ${r.from.hi}` : 'sysmis';
      return `${from} -> ${r.to.to === 'value' ? ruleValue(r.to.value) : 'sysmis'}`;
    })
    .join('; ');
}

const list = (xs: Scalar[]) => xs.map((x) => escapeText(String(x), /[\\;,\n]/g)).join('; ');

export function fill(step: StepKind, variables: Variable[]): Filled {
  // The settings of each kind are the engine's; the cast stands in for 23 separate types.
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const s = step as any;
  const out: Filled = { vars: s.vars ?? s.items ?? (s.var ? [s.var] : []), f: {}, ids: [], carry: [], mcols: [] };
  const f = out.f;
  const text = (k: string, v: unknown) => {
    if (v !== undefined && v !== null) f[k] = String(v);
  };
  const name = (id: string) => variables.find((v) => v.id === id)?.name ?? id;
  for (const k of ['name', 'label', 'note', 'reason', 'rule', 'formula', 'min', 'max', 'method', 'minAnswered', 'otherwise', 'flag', 'separator', 'prefix', 'indexName', 'indexLabel', 'index', 'scale', 'level', 'unparsable', 'blank', 'flagName']) text(k, s[k]);
  switch (step.type) {
    case 'setMissing':
      f.codes = pairsField(s.codes);
      text('rangeLo', s.range?.[0]);
      text('rangeHi', s.range?.[1]);
      break;
    case 'markSkipped':
      f.skipAll = s.rule ? 'no' : 'yes';
      break;
    case 'reverseCode':
      f.into = s.intoSuffix ? 'new' : 'same';
      text('suffix', s.intoSuffix);
      break;
    case 'recode':
      f.rules = rulesField(s.rules);
      f.into = s.into ? 'new' : 'same';
      text('newName', s.into?.name);
      text('newLabel', s.into?.label);
      if (s.labels) f.labels = pairsField(s.labels);
      break;
    case 'setValueLabels':
      f.labels = pairsField(s.labels);
      break;
    case 'flagSpeed':
      f.cutBy = s.belowSeconds === undefined ? 'median' : 'seconds';
      text('cutoff', s.belowSeconds ?? s.belowMedianFraction);
      break;
    case 'flagAttention':
      f.correct = list(s.correct);
      f.missingFails = s.missingFails ? 'yes' : 'no';
      break;
    case 'splitMultiple':
      f.options = (s.options as string[]).map((o) => escapeText(o, /[\\;\n]/g)).join('\n');
      break;
    case 'stack':
      out.vars = s.groups[0].vars;
      f.name = s.groups[0].name;
      f.label = s.groups[0].label ?? '';
      f.groups = s.groups
        .slice(1)
        .map((g: { name: string; vars: string[] }) => `${g.name} = ${g.vars.map(name).join(', ')}`)
        .join('\n');
      f.indexValues = list(s.indexValues);
      break;
    case 'unstack':
      out.vars = s.values;
      out.ids = s.ids;
      out.carry = s.carry ?? [];
      f.levels = list(s.levels);
      break;
    case 'merge':
      f.mfile = s.file;
      text('kvar', s.keys[0]?.var);
      text('kcol', s.keys[0]?.column);
      text('kvar2', s.keys[1]?.var);
      text('kcol2', s.keys[1]?.column);
      out.mcols = s.columns.map((c: { column: string }) => c.column);
      f.allowRepeats = s.allowRepeats ? 'yes' : 'no';
      break;
  }
  return out;
}

/** Settings in one form: numbers as text (1 and "1" are the same code), keys in order, empty ones left out. */
function plain(x: unknown): unknown {
  if (Array.isArray(x)) return x.map(plain);
  if (x && typeof x === 'object')
    return Object.fromEntries(
      Object.entries(x)
        .filter(([, v]) => v !== undefined && v !== null && v !== '')
        .sort(([a], [b]) => (a < b ? -1 : 1))
        .map(([k, v]) => [k, plain(v)]),
    );
  return typeof x === 'number' ? String(x) : x;
}

export function same(a: StepKind, b: StepKind): boolean {
  return JSON.stringify(plain(a)) === JSON.stringify(plain(b));
}
