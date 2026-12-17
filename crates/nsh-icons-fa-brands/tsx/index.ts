// Generated NSH module (nshm) entry for `fa-brands`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fa-brands";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fa-brands" as const;

export const meta = {
  prefix: "fa-brands",
  name: "Font Awesome 5 Brands",
  author: "Fonticons, Inc. (Dave Gandy)",
  license: "CC-BY-4.0",
  count: 458,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
