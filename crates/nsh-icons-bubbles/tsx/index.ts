// Generated NSH module (nshm) entry for `bubbles`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bubbles";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bubbles" as const;

export const meta = {
  prefix: "bubbles",
  name: "Bubbles",
  author: "Leemons",
  license: "MIT",
  count: 409,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
