// Generated NSH module (nshm) entry for `token`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-token";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "token" as const;

export const meta = {
  prefix: "token",
  name: "Web3 Icons",
  author: "0xa3k5",
  license: "MIT",
  count: 1839,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
