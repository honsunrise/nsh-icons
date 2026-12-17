// Generated NSH module (nshm) entry for `iwwa`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-iwwa";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "iwwa" as const;

export const meta = {
  prefix: "iwwa",
  name: "IWWA Icons",
  author: "innowatio",
  license: "Apache-2.0",
  count: 105,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
