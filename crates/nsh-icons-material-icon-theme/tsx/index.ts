// Generated NSH module (nshm) entry for `material-icon-theme`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-material-icon-theme";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "material-icon-theme" as const;

export const meta = {
  prefix: "material-icon-theme",
  name: "Material Icon Theme",
  author: "Material Extensions",
  license: "MIT",
  count: 911,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
