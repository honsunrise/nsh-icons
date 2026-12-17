// Generated NSH module (nshm) entry for `academicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-academicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "academicons" as const;

export const meta = {
  prefix: "academicons",
  name: "Academicons",
  author: "James Walsh",
  license: "OFL-1.1",
  count: 158,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
