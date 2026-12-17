// Generated NSH module (nshm) entry for `lucide-animated`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-lucide-animated";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "lucide-animated" as const;

export const meta = {
  prefix: "lucide-animated",
  name: "Lucide Animated",
  author: "Dmytro Tovstokoryi (pqoqubbw)",
  license: "MIT",
  count: 469,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
