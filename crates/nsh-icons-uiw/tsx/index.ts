// Generated NSH module (nshm) entry for `uiw`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-uiw";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "uiw" as const;

export const meta = {
  prefix: "uiw",
  name: "uiw icons",
  author: "uiw contributors",
  license: "MIT",
  count: 214,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
