// Generated NSH module (nshm) entry for `fontelico`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-fontelico";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "fontelico" as const;

export const meta = {
  prefix: "fontelico",
  name: "Fontelico",
  author: "Fontello",
  license: "CC-BY-SA-3.0",
  count: 34,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
