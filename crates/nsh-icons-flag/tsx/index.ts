// Generated NSH module (nshm) entry for `flag`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-flag";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "flag" as const;

export const meta = {
  prefix: "flag",
  name: "Flag Icons",
  author: "Panayiotis Lipiridis",
  license: "MIT",
  count: 271,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
