// Generated NSH module (nshm) entry for `matita`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-matita";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "matita" as const;

export const meta = {
  prefix: "matita",
  name: "Matita Icons",
  author: "matita.dev (herocreativ)",
  license: "MIT",
  count: 1149,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
