// Generated NSH module (nshm) entry for `gravity-ui`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-gravity-ui";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "gravity-ui" as const;

export const meta = {
  prefix: "gravity-ui",
  name: "Gravity UI Icons",
  author: "YANDEX LLC",
  license: "MIT",
  count: 809,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
