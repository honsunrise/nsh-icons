// Generated NSH module (nshm) entry for `streamline-guidance`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-guidance";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-guidance" as const;

export const meta = {
  prefix: "streamline-guidance",
  name: "Streamline Guidance (duplicate)",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 360,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
