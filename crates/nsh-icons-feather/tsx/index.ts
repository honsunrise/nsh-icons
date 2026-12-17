// Generated NSH module (nshm) entry for `feather`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-feather";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "feather" as const;

export const meta = {
  prefix: "feather",
  name: "Feather Icons",
  author: "Cole Bemis",
  license: "MIT",
  count: 287,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
