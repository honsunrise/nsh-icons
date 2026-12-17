// Generated NSH module (nshm) entry for `fa7-regular`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fa7-regular";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fa7-regular" as const;

export const meta = {
  prefix: "fa7-regular",
  name: "Font Awesome 7 Regular",
  author: "Fonticons, Inc. (Dave Gandy)",
  license: "CC-BY-4.0",
  count: 273,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
