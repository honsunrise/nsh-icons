// Generated NSH module (nshm) entry for `clarity`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-clarity";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "clarity" as const;

export const meta = {
  prefix: "clarity",
  name: "Clarity",
  author: "VMware",
  license: "MIT",
  count: 1121,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
