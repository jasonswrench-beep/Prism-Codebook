// Shapes of the engine's answers (crates/prismcodebook-api). Only the fields the screens use are listed.

export type VarType = 'numeric' | 'text' | 'date';
export type Level = 'nominal' | 'ordinal' | 'scale';
export type Role = 'normal' | 'identifier';
export type Scalar = number | string;

export interface ValueLabel {
  value: Scalar;
  label: string;
}
export interface MissingCode {
  value: Scalar;
  meaning?: string;
}
export interface MissingDecl {
  codes: MissingCode[];
  range?: [number, number];
  blank: 'systemMissing' | 'valid';
}
export interface ScaleInfo {
  scales?: string[];
  reversed?: boolean;
  min?: number;
  max?: number;
}
export interface Variable {
  id: string;
  name: string;
  originalName: string;
  label: string;
  type: VarType;
  level: Level;
  role: Role;
  origin: { kind: 'source' } | { kind: 'derived'; step: string };
  valueLabels: ValueLabel[];
  missing: MissingDecl;
  missingText: string;
  scale?: ScaleInfo;
  notes: string[];
  explanation: string[];
}

export interface SchemaDiff {
  var: string;
  what: string;
  expected: string;
  found: string;
}
export interface Outcome {
  summary: string;
  valuesChanged: number;
  rowsAffected: number;
  rowsRemoved: number;
  warnings: string[];
}
export type StepResult =
  | { result: 'reproduced'; outcome: Outcome }
  | { result: 'stopped'; diffs: SchemaDiff[] }
  | { result: 'failed'; error: string }
  | { result: 'skipped'; reason: string }
  | { result: 'notRun' };

export type StepKind = { type: string; [k: string]: unknown };

export interface StepView {
  id: string;
  title: string;
  description: string;
  note?: string | null;
  applied: string;
  status: { state: 'active' } | { state: 'skipped'; reason: string };
  result?: StepResult | null;
  step: StepKind;
}

export interface Unmatched {
  id: string;
  originalName: string;
  candidates: string[];
}
export interface ImportReport {
  unmatched: Unmatched[];
  newColumns: string[];
  mapped: [string, string][];
  typeChanges: { id: string; column: string; expected: VarType; found: VarType; examples: string[] }[];
  notes: string[];
}
export interface StepLog {
  step: string;
  title: string;
  updated: boolean;
  result: StepResult['result'];
  outcome?: Outcome;
  diffs?: SchemaDiff[];
  error?: string;
  reason?: string;
}
export interface Run {
  import: ImportReport;
  steps: StepLog[];
  stoppedAt: string | null;
  rows: number;
}

export interface SourceEntry {
  id: string;
  file: string;
  originalPath: string;
  sha256: string;
  bytes: number;
  imported: string;
  format: string;
  label?: string;
  recipeVersion?: number;
}

export interface State {
  open: boolean;
  name: string;
  pdfFont?: { family: string; mono?: string } | null;
  folder: string;
  source: SourceEntry;
  sources: SourceEntry[];
  rows: number;
  sourceRows: number;
  recipe: {
    version: number;
    created: string;
    steps: StepView[];
    history: { version: number; date: string; summary: string }[];
    nextStep: string;
    /** The change that Undo or Redo would act on, in the words of the history. */
    undo?: string | null;
    redo?: string | null;
  };
  variables: Variable[];
  run: Run;
  replay: boolean;
}

export interface ColumnGuess {
  name: string;
  varType: VarType;
  level: Level;
  role: Role;
  dateFormatHint?: string;
  why: string;
  label: string;
  valueLabels: number;
  missing: string;
}
export interface ImportPreview {
  path: string;
  format: string;
  delimiter?: string | null;
  encoding?: string | null;
  sheet?: string | null;
  sheets: string[];
  multiHeader: boolean;
  headerRows?: string | null;
  rows: number;
  notes: string[];
  columns: ColumnGuess[];
  sample: string[][];
}

export interface Freq {
  value: string;
  label?: string | null;
  count: number;
  kind: 'valid' | 'declaredMissing' | 'systemMissing';
}
export interface VarProfile {
  id: string;
  name: string;
  rows: number;
  valid: number;
  declaredMissing: number;
  systemMissing: number;
  missingReasons: [string, number][];
  distinct: number;
  freqs: Freq[];
  freqsTruncated: boolean;
  summary?: { n: number; mean: number; sd?: number | null; min: number; q1: number; median: number; q3: number; max: number } | null;
  outOfRange: [string, number][];
  chartText: string;
}
export interface FileProfile {
  rows: number;
  variables: VarProfile[];
  missingPerRow: [number, number][];
  patternVars: string[];
  patterns: { pattern: string; count: number }[];
  duplicateRows: number[][];
  duplicateIds: { variable: string; value: string; rows: number[] }[];
  identifiers: IdFinding[];
}

export interface IdFinding {
  var: string;
  name: string;
  kind: 'email' | 'phone' | 'ipAddress' | 'webAddress' | 'streetAddress' | 'postcode' | 'coordinates' | 'personName' | 'dateOfBirth' | 'idNumber' | 'columnName';
  rows: number;
  examples: { row: number; text: string }[];
  reason: string;
}

export type Cell = string | null | { v: string; k: 'd' | 's'; r?: string };
export interface Page {
  start: number;
  total: number;
  columns: string[];
  rows: { row: number; cells: Cell[] }[];
}

export interface Preview {
  ok: boolean;
  error?: string | null;
  outcome?: Outcome | null;
  changedValues: number;
  rowsAffected: number;
  rowsRemoved: number;
  rowsAfter: number;
  newVariables: string[];
  samples: { row: number; variable: string; before: string; after: string }[];
  warnings: string[];
  /** For an edited step: how the final data change. */
  effect?: Effect | null;
}

export interface Effect {
  rowsBefore: number;
  rowsAfter: number;
  rowsLeftOut: number;
  rowsBroughtIn: number;
  changed: { name: string; values: number }[];
  added: string[];
  removed: string[];
  described: string[];
}

/** A step opened for editing, with the variables as they are just before it runs. */
export interface OpenStep {
  id: string;
  title: string;
  step: StepKind;
  note?: string | null;
  status: StepView['status'];
  variables: Variable[];
  rows: number;
}

export interface Decisions {
  mappings: { id: string; column: string }[];
  skips: { step: string; reason: string }[];
  updates: { step: string; kind: StepKind }[];
}

export interface ReplayState {
  path: string;
  recipeVersion: number;
  complete: boolean;
  stoppedAt: string | null;
  run: Run;
  steps: { id: string; title: string; description: string; step: StepKind; log?: StepLog }[];
  decisions: Decisions;
  columns: string[];
  rows: number;
  fromProject: boolean;
}
