import type { Scalar, State, Variable } from './types';

export function varName(state: State, id: string): string {
  return state.variables.find((v) => v.id === id)?.name ?? id;
}

/** Splits typed text at separators. A character after a backslash is part of the text, so `\;` is a semicolon in a
 * label. The pieces keep their backslashes until `unescapeText`. */
export function splitText(text: string, ...separators: string[]): string[] {
  const out = [''];
  for (let i = 0; i < text.length; ) {
    const sep = separators.find((s) => text.startsWith(s, i));
    if (sep) {
      out.push('');
      i += sep.length;
    } else {
      const n = text[i] === '\\' ? 2 : 1;
      out[out.length - 1] += text.slice(i, i + n);
      i += n;
    }
  }
  return out.map((p) => p.trim());
}

export function unescapeText(t: string): string {
  return t.replace(/\\([\s\S])/g, '$1');
}

export function escapeText(t: string, special: RegExp): string {
  return t.replace(special, (m) => `\\${m}`);
}

/** Parses "1 = Strongly disagree; 2 = Disagree" into pairs. Values that read as numbers become numbers. */
export function parsePairs(text: string, forText = false): { value: Scalar; label: string }[] {
  return splitText(text, ';', '\n')
    .filter((p) => p.length > 0)
    .map((p) => {
      const [v, ...rest] = splitText(p, '=');
      return { value: toScalar(v, forText), label: unescapeText(rest.length ? p.slice(p.indexOf('=', v.length) + 1).trim() : '') };
    });
}

/** A typed value. For a text variable only a number written the plain way is one, so a code such as 01 keeps its zero. */
export function toScalar(v: string, forText = false): Scalar {
  const t = unescapeText(v.trim());
  const n = Number(t);
  return t !== '' && !Number.isNaN(n) && (!forText || String(n) === t) ? n : t;
}

/** Pairs as typed into a field; `parsePairs` reads them back. */
export function pairsField(items: { value: Scalar; label?: string; meaning?: string }[]): string {
  return items
    .map((p) => {
      const label = p.label ?? p.meaning ?? '';
      return escapeText(String(p.value), /[\\;=\n]/g) + (label ? ` = ${escapeText(label, /[\\;\n]/g)}` : '');
    })
    .join('; ');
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
