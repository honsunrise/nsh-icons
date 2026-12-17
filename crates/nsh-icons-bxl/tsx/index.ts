// Generated NSH module (nshm) entry for `bxl`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bxl";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bxl" as const;

export const meta = {
  prefix: "bxl",
  name: "Boxicons Brands",
  author: "Boxicons",
  license: "MIT",
  count: 295,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
