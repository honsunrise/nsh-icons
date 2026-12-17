// Generated NSH module (nshm) entry for `flowbite`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-flowbite";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "flowbite" as const;

export const meta = {
  prefix: "flowbite",
  name: "Flowbite Icons",
  author: "Themesberg",
  license: "MIT",
  count: 751,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
