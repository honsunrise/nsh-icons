// Generated NSH module (nshm) entry for `svg-spinners`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-svg-spinners";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "svg-spinners" as const;

export const meta = {
  prefix: "svg-spinners",
  name: "SVG Spinners",
  author: "Utkarsh Verma",
  license: "MIT",
  count: 92,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
