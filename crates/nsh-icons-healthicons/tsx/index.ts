// Generated NSH module (nshm) entry for `healthicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-healthicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "healthicons" as const;

export const meta = {
  prefix: "healthicons",
  name: "Health Icons",
  author: "Resolve to Save Lives",
  license: "CC0-1.0",
  count: 2128,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
