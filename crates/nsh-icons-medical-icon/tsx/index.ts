// Generated NSH module (nshm) entry for `medical-icon`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-medical-icon";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "medical-icon" as const;

export const meta = {
  prefix: "medical-icon",
  name: "Medical Icons",
  author: "Samuel Frémondière",
  license: "MIT",
  count: 144,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
