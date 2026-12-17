// Generated NSH module (nshm) entry for `typcn`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-typcn";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "typcn" as const;

export const meta = {
  prefix: "typcn",
  name: "Typicons",
  author: "Stephen Hutchings",
  license: "CC-BY-SA-4.0",
  count: 336,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
