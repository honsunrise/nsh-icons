// Generated NSH module (nshm) entry for `simple-line-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-simple-line-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "simple-line-icons" as const;

export const meta = {
  prefix: "simple-line-icons",
  name: "Simple line icons",
  author: "Sabbir Ahmed & contributors",
  license: "MIT",
  count: 189,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
