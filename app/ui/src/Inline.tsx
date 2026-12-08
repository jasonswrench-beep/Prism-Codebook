// Step descriptions mark variable names with backticks, as the Markdown report does. Here they are shown as code.

export function Inline(props: { text: string | undefined | null }) {
  const parts = (props.text ?? '').split('`');
  return <>{parts.map((p, i) => (i % 2 === 1 ? <code key={i}>{p}</code> : p))}</>;
}
