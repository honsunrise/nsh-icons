// Generated NSH module (nshm) entry for `carbon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-carbon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "carbon" as const;

export const meta = {
  prefix: "carbon",
  name: "Carbon",
  author: "IBM",
  license: "Apache-2.0",
  count: 2779,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
