// How a change to the recipe changes the final data, once every step has run again.

import type { Effect } from './types';

const rows = (n: number) => `${n} ${n === 1 ? 'row' : 'rows'}`;

export function unchanged(e: Effect): boolean {
  return !e.rowsLeftOut && !e.rowsBroughtIn && !e.changed.length && !e.added.length && !e.removed.length && !e.described.length;
}

export function EffectList({ e }: { e: Effect }) {
  if (unchanged(e)) return <p>The final data stay the same.</p>;
  return (
    <ul className="facts">
      {e.rowsBefore !== e.rowsAfter && (
        <li>
          {rows(e.rowsBefore)} become {e.rowsAfter}
        </li>
      )}
      {e.rowsLeftOut > 0 && <li>{rows(e.rowsLeftOut)} no longer in the data</li>}
      {e.rowsBroughtIn > 0 && <li>{rows(e.rowsBroughtIn)} newly in the data</li>}
      {e.changed.map((c) => (
        <li key={c.name}>
          <span className="mono">{c.name}</span>: {c.values} {c.values === 1 ? 'value changes' : 'values change'}
        </li>
      ))}
      {e.added.length > 0 && <li>New: {e.added.join(', ')}</li>}
      {e.removed.length > 0 && <li>No longer made: {e.removed.join(', ')}</li>}
      {e.described.length > 0 && <li>Described differently, with the same values: {e.described.join(', ')}</li>}
    </ul>
  );
}
