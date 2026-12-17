// Generated NSH module (nshm) entry for `lucide-lab`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-lucide-lab";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "lucide-lab" as const;

export const meta = {
  prefix: "lucide-lab",
  name: "Lucide Lab",
  author: "Lucide Icons and Contributors",
  license: "ISC",
  count: 373,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
