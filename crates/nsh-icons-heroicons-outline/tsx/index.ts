// Generated NSH module (nshm) entry for `heroicons-outline`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-heroicons-outline";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "heroicons-outline" as const;

export const meta = {
  prefix: "heroicons-outline",
  name: "Heroicons Outline",
  author: "Tailwind Labs, Inc.",
  license: "MIT",
  count: 324,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
