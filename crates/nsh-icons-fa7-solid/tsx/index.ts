// Generated NSH module (nshm) entry for `fa7-solid`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fa7-solid";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fa7-solid" as const;

export const meta = {
  prefix: "fa7-solid",
  name: "Font Awesome 7 Solid",
  author: "Fonticons, Inc. (Dave Gandy)",
  license: "CC-BY-4.0",
  count: 2001,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
