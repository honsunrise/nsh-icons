// Generated NSH module (nshm) entry for `mono-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mono-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mono-icons" as const;

export const meta = {
  prefix: "mono-icons",
  name: "Mono Icons",
  author: "Mono Company BV",
  license: "MIT",
  count: 180,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
