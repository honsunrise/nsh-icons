// Generated NSH module (nshm) entry for `streamline-stickies-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-streamline-stickies-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "streamline-stickies-color" as const;

export const meta = {
  prefix: "streamline-stickies-color",
  name: "Streamline Stickies Color",
  author: "Streamline (Webalys)",
  license: "CC-BY-4.0",
  count: 100,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
