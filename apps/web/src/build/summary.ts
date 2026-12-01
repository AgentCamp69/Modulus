export type Severity = "error" | "warning" | "note";

export interface CompilerDiagnostic {
  severity: Severity;
  code: string | null;
  message: string;
  file: string | null;
  line: number | null;
  column: number | null;
  start: number | null;
  end: number | null;
}

export interface ValidationFinding {
  severity: "error" | "warning";
  location: string;
  message: string;
}

export type BuildStatus = "succeeded" | "failed" | "cancelled";

export interface BuildSummary {
  status: BuildStatus;
  stage: string | null;
  message: string | null;
  diagnostics: CompilerDiagnostic[];
  findings: ValidationFinding[];
  classes: string[];
  jarSize: number | null;
}

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

class SummaryFormatError extends Error {
  constructor(path: string, expected: string) {
    super(`engine summary: ${path} should be ${expected}`);
  }
}

function record(value: Json, path: string): { [key: string]: Json } {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new SummaryFormatError(path, "an object");
  return value;
}

function list(value: Json | undefined, path: string): Json[] {
  if (!Array.isArray(value)) throw new SummaryFormatError(path, "an array");
  return value;
}

function text(value: Json | undefined, path: string): string {
  if (typeof value !== "string") throw new SummaryFormatError(path, "a string");
  return value;
}

function optionalText(value: Json | undefined, path: string): string | null {
  return value === null || value === undefined ? null : text(value, path);
}

function optionalNumber(value: Json | undefined, path: string): number | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "number") throw new SummaryFormatError(path, "a number");
  return value;
}

function oneOf<T extends string>(value: Json | undefined, allowed: readonly T[], path: string): T {
  const candidate = text(value, path);
  const match = allowed.find((option) => option === candidate);
  if (match === undefined) throw new SummaryFormatError(path, allowed.join(" | "));
  return match;
}

function diagnostic(value: Json, path: string): CompilerDiagnostic {
  const fields = record(value, path);
  return {
    severity: oneOf(fields.severity, ["error", "warning", "note"] as const, `${path}.severity`),
    code: optionalText(fields.code, `${path}.code`),
    message: text(fields.message, `${path}.message`),
    file: optionalText(fields.file, `${path}.file`),
    line: optionalNumber(fields.line, `${path}.line`),
    column: optionalNumber(fields.column, `${path}.column`),
    start: optionalNumber(fields.start, `${path}.start`),
    end: optionalNumber(fields.end, `${path}.end`),
  };
}

function finding(value: Json, path: string): ValidationFinding {
  const fields = record(value, path);
  return {
    severity: oneOf(fields.severity, ["error", "warning"] as const, `${path}.severity`),
    location: text(fields.location, `${path}.location`),
    message: text(fields.message, `${path}.message`),
  };
}

export function parseBuildSummary(json: string): BuildSummary {
  const fields = record(JSON.parse(json) as Json, "summary");
  return {
    status: oneOf(fields.status, ["succeeded", "failed", "cancelled"] as const, "status"),
    stage: optionalText(fields.stage, "stage"),
    message: optionalText(fields.message, "message"),
    diagnostics: list(fields.diagnostics, "diagnostics").map((d, i) => diagnostic(d, `diagnostics[${i}]`)),
    findings: list(fields.findings, "findings").map((f, i) => finding(f, `findings[${i}]`)),
    classes: list(fields.classes, "classes").map((c, i) => text(c, `classes[${i}]`)),
    jarSize: optionalNumber(fields.jarSize, "jarSize"),
  };
}
