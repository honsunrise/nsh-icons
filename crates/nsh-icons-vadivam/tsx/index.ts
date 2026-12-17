// Generated NSH module (nshm) entry for `vadivam`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-vadivam";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "vadivam" as const;

export const meta = {
  prefix: "vadivam",
  name: "Vadivam",
  author: "Praveen Juge",
  license: "MIT",
  count: 4040,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
