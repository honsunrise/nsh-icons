// Generated NSH module (nshm) entry for `selfhst`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-selfhst";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "selfhst" as const;

export const meta = {
  prefix: "selfhst",
  name: "selfh.st/icons",
  author: "selfh.st",
  license: "CC-BY-4.0",
  count: 7377,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
