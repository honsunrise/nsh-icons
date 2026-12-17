// Generated NSH module (nshm) entry for `topcoat`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-topcoat";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "topcoat" as const;

export const meta = {
  prefix: "topcoat",
  name: "TopCoat Icons",
  author: "Adobe Systems Incorporated / TopCoat",
  license: "Apache-2.0",
  count: 89,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
