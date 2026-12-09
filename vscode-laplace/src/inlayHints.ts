// Parameter-name inlay hints: laplace-lsp sends every hint, each marked
// with whether its argument is a literal (`data.literal`); the setting
// `laplace.inlayHints.parameterNames` decides which ones are shown, here,
// so the server needs no configuration. VS Code's own
// `editor.inlayHints.enabled` still turns all hints on or off.

export const PARAMETER_NAMES_SETTING = "inlayHints.parameterNames";

export type ParameterNames = "all" | "literals" | "none";

/// The hints `mode` keeps: all of them, those before a literal argument
/// (a number, `true`/`false`, a string), or none. A hint without the mark
/// (from an older server) counts as not literal.
export function filterHints<T extends object>(hints: T[], mode: ParameterNames): T[] {
  switch (mode) {
    case "none":
      return [];
    case "literals":
      return hints.filter((h) => (h as { data?: { literal?: unknown } }).data?.literal === true);
    default:
      return hints;
  }
}
