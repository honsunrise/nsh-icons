// Generated NSH module (nshm) entry for `brandico`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-brandico";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "brandico" as const;

export const meta = {
  prefix: "brandico",
  name: "Brandico",
  author: "Fontello",
  license: "CC-BY-SA-3.0",
  count: 45,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
