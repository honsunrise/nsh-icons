// Generated NSH module (nshm) entry for `token-branded`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-token-branded";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "token-branded" as const;

export const meta = {
  prefix: "token-branded",
  name: "Web3 Icons Branded",
  author: "0xa3k5",
  license: "MIT",
  count: 4165,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
