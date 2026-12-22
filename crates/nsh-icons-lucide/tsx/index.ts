// Generated NSH module (nshm) entry for `lucide`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-lucide";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "lucide" as const;

export const meta = {
  prefix: "lucide",
  name: "Lucide",
  author: "Lucide Icons and Contributors",
  license: "ISC AND MIT",
  count: 2212,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
