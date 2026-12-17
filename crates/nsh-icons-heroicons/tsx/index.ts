// Generated NSH module (nshm) entry for `heroicons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-heroicons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "heroicons" as const;

export const meta = {
  prefix: "heroicons",
  name: "Heroicons",
  author: "Tailwind Labs, Inc.",
  license: "MIT",
  count: 1288,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
