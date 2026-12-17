// Generated NSH module (nshm) entry for `heroicons-solid`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-heroicons-solid";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "heroicons-solid" as const;

export const meta = {
  prefix: "heroicons-solid",
  name: "Heroicons Solid",
  author: "Tailwind Labs, Inc.",
  license: "MIT",
  count: 964,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
