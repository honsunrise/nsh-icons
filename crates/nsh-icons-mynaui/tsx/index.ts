// Generated NSH module (nshm) entry for `mynaui`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-mynaui";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "mynaui" as const;

export const meta = {
  prefix: "mynaui",
  name: "MynaUI Icons",
  author: "Praveen Juge",
  license: "MIT",
  count: 2622,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
