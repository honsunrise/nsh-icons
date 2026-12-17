// Generated NSH module (nshm) entry for `fe`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fe";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fe" as const;

export const meta = {
  prefix: "fe",
  name: "Feather Icon",
  author: "Megumi Hano",
  license: "MIT",
  count: 255,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
