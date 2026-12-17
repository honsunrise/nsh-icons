// Generated NSH module (nshm) entry for `bytesize`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-bytesize";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "bytesize" as const;

export const meta = {
  prefix: "bytesize",
  name: "Bytesize Icons",
  author: "Dan Klammer",
  license: "MIT",
  count: 101,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
