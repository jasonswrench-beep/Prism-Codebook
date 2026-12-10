// The interface icons of the design proposal (src/icons, 16 px, drawn in currentColor). Every icon sits beside a
// visible label, so it is hidden from screen readers.

const files = import.meta.glob('./icons/*.svg', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const icons: Record<string, string> = Object.fromEntries(Object.entries(files).map(([path, svg]) => [path.slice(8, -4), svg]));

export type IconName =
  | 'tab-data' | 'tab-recipe' | 'tab-profile' | 'tab-waves' | 'tab-export' | 'tab-share' | 'tab-replay'
  | 'type-number' | 'type-text' | 'type-date'
  | 'project-new' | 'project-open' | 'file-add' | 'source-locked'
  | 'step-missing' | 'step-reverse' | 'step-score' | 'step-recode' | 'step-compute' | 'step-flag' | 'step-exclude'
  | 'step-stack' | 'step-merge' | 'step-label' | 'step-convert'
  | 'undo' | 'redo' | 'edit' | 'move-up' | 'move-down'
  | 'preview' | 'apply' | 'remove' | 'template' | 'adopt' | 'compare'
  | 'status-ok' | 'status-warn' | 'status-error';

export function Icon(props: { name: IconName; size?: number; className?: string }) {
  const size = props.size ?? 16;
  return (
    <span
      className={`icon${props.className ? ` ${props.className}` : ''}`}
      style={{ width: size, height: size }}
      aria-hidden="true"
      dangerouslySetInnerHTML={{ __html: icons[props.name] ?? '' }}
    />
  );
}

/** The icon for each kind of step, used in the step builder's heading and the recipe list. */
export function stepIcon(type: string): IconName {
  switch (type) {
    case 'setMissing':
    case 'markSkipped':
      return 'step-missing';
    case 'reverseCode':
      return 'step-reverse';
    case 'scaleScore':
      return 'step-score';
    case 'recode':
      return 'step-recode';
    case 'compute':
    case 'standardize':
      return 'step-compute';
    case 'flag':
    case 'flagSpeed':
    case 'flagStraightline':
    case 'flagAttention':
      return 'step-flag';
    case 'excludeFlagged':
      return 'step-exclude';
    case 'stack':
    case 'unstack':
    case 'splitMultiple':
      return 'step-stack';
    case 'merge':
      return 'step-merge';
    case 'toNumeric':
    case 'toText':
      return 'step-convert';
    default:
      return 'step-label';
  }
}
