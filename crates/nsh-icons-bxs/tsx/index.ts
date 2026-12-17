// Generated NSH module (nshm) entry for `bxs`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bxs";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bxs" as const;

export const meta = {
  prefix: "bxs",
  name: "Boxicons Filled",
  author: "Boxicons",
  license: "MIT",
  count: 1884,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
