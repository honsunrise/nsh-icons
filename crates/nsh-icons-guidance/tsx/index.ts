// Generated NSH module (nshm) entry for `guidance`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-guidance";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "guidance" as const;

export const meta = {
  prefix: "guidance",
  name: "Streamline Guidance",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 360,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
