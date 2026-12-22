// Generated NSH module (nshm) entry for `codex`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-codex";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "codex" as const;

export const meta = {
  prefix: "codex",
  name: "CodeX Icons",
  author: "CodeX",
  license: "MIT",
  count: 222,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
