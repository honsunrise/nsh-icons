// Generated NSH module (nshm) entry for `iconoven`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-iconoven";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "iconoven" as const;

export const meta = {
  prefix: "iconoven",
  name: "IconOven",
  author: "Appic Marketing LLC (IconOven)",
  license: "MIT",
  count: 13094,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
