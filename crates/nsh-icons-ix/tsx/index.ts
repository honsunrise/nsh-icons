// Generated NSH module (nshm) entry for `ix`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ix";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ix" as const;

export const meta = {
  prefix: "ix",
  name: "Siemens IX Icons",
  author: "Siemens AG",
  license: "MIT",
  count: 1490,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
