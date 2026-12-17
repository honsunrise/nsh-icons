// Generated NSH module (nshm) entry for `lucide-extended`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-lucide-extended";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "lucide-extended" as const;

export const meta = {
  prefix: "lucide-extended",
  name: "Lucide Extended",
  author: "Applifted and Lucide Icons contributors",
  license: "ISC",
  count: 2900,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
