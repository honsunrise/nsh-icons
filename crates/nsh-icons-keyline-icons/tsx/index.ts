// Generated NSH module (nshm) entry for `keyline-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-keyline-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "keyline-icons" as const;

export const meta = {
  prefix: "keyline-icons",
  name: "Keyline Icons",
  author: "Keyline Icons",
  license: "MIT",
  count: 21848,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
