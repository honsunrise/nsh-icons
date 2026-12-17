// Generated NSH module (nshm) entry for `eva`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-eva";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "eva" as const;

export const meta = {
  prefix: "eva",
  name: "Eva Icons",
  author: "Akveo",
  license: "MIT",
  count: 490,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
