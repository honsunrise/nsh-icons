// Generated NSH module (nshm) entry for `mdi-light`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mdi-light";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mdi-light" as const;

export const meta = {
  prefix: "mdi-light",
  name: "Material Design Light",
  author: "Pictogrammers",
  license: "Apache-2.0",
  count: 284,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
