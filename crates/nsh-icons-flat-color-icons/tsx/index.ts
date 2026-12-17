// Generated NSH module (nshm) entry for `flat-color-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-flat-color-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "flat-color-icons" as const;

export const meta = {
  prefix: "flat-color-icons",
  name: "Flat Color Icons",
  author: "Icons8",
  license: "MIT",
  count: 329,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
