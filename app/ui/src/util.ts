import type { Scalar, State, Variable } from './types';

export function varName(state: State, id: string): string {
  return state.variables.find((v) => v.id === id)?.name ?? id;
}

/** Parses "1 = Strongly disagree; 2 = Disagree" into pairs. Values that read as numbers become numbers. */
export function parsePairs(text: string): { value: Scalar; label: string }[] {
  return text
    .split(/[;\n]/)
    .map((p) => p.trim())
    .filter((p) => p.length > 0)
    .map((p) => {
      const i = p.indexOf('=');
      const v = (i >= 0 ? p.slice(0, i) : p).trim();
      const label = i >= 0 ? p.slice(i + 1).trim() : '';
      return { value: toScalar(v), label };
    });
}

export function toScalar(v: string): Scalar {
  const t = v.trim();
  return t !== '' && !Number.isNaN(Number(t)) ? Number(t) : t;
}

export function pairsText(items: { value: Scalar; label?: string; meaning?: string }[]): string {
  return items.map((p) => `${p.value}${(p.label ?? p.meaning) ? ` = ${p.label ?? p.meaning}` : ''}`).join('; ');
}

export function shortDate(iso: string): string {
  return iso.slice(0, 10);
}

export function isNumeric(v: Variable): boolean {
  return v.type === 'numeric';
}

export function fmt(x: number | null | undefined, digits = 3): string {
  if (x === null || x === undefined || Number.isNaN(x)) return '';
  const r = Math.round(x * 10 ** digits) / 10 ** digits;
  return String(r);
}
