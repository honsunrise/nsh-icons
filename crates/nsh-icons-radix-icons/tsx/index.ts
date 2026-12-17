// Generated NSH module (nshm) entry for `radix-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-radix-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "radix-icons" as const;

export const meta = {
  prefix: "radix-icons",
  name: "Radix Icons",
  author: "WorkOS",
  license: "MIT",
  count: 332,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
