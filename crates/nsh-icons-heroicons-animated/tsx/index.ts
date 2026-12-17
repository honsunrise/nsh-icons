// Generated NSH module (nshm) entry for `heroicons-animated`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-heroicons-animated";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "heroicons-animated" as const;

export const meta = {
  prefix: "heroicons-animated",
  name: "Heroicons Animated",
  author: "Aniket Pawar",
  license: "MIT",
  count: 316,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
