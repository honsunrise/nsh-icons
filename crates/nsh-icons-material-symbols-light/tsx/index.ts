// Generated NSH module (nshm) entry for `material-symbols-light`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-material-symbols-light";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "material-symbols-light" as const;

export const meta = {
  prefix: "material-symbols-light",
  name: "Material Symbols Light",
  author: "Google",
  license: "Apache-2.0",
  count: 24942,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
