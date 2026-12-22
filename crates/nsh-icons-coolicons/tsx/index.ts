// Generated NSH module (nshm) entry for `coolicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-coolicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "coolicons" as const;

export const meta = {
  prefix: "coolicons",
  name: "coolicons",
  author: "Kryston Schwarze",
  license: "MIT",
  count: 2084,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
