// Generated NSH module (nshm) entry for `majesticons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-majesticons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "majesticons" as const;

export const meta = {
  prefix: "majesticons",
  name: "Majesticons",
  author: "Gerrit Halfmann",
  license: "MIT",
  count: 760,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
