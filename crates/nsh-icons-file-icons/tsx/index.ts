// Generated NSH module (nshm) entry for `file-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-file-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "file-icons" as const;

export const meta = {
  prefix: "file-icons",
  name: "File Icons",
  author: "John Gardner",
  license: "ISC",
  count: 931,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
