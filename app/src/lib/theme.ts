// The app's color tokens, the same ones the gpui build uses (`src/ui/theme.rs`),
// so the two front ends look like one app. The values are derived from the Ayu
// seed exactly as `src/ui/pi_gui_theme.rs` derives them.

export interface ThemeColors {
  titleBarBackground: string;
  titleBarInactiveBackground: string;
  panelBackground: string;
  editorBackground: string;
  elevatedSurfaceBackground: string;
  elementBackground: string;
  elementHover: string;
  elementActive: string;
  elementSelected: string;
  ghostElementHover: string;
  ghostElementActive: string;
  ghostElementSelected: string;
  border: string;
  borderVariant: string;
  borderFocused: string;
  text: string;
  textMuted: string;
  textPlaceholder: string;
  textDisabled: string;
  textAccent: string;
  icon: string;
  iconMuted: string;
  iconDisabled: string;
  iconAccent: string;
  error: string;
  errorBackground: string;
  warning: string;
  warningBackground: string;
  success: string;
  successBackground: string;
  info: string;
  infoBackground: string;
  codeBlockBackground: string;
}

export const AYU_DARK: ThemeColors = {
  titleBarBackground: "#0b0e14",
  titleBarInactiveBackground: "#080a0e",
  panelBackground: "#090c11",
  editorBackground: "#0b0e14",
  elevatedSurfaceBackground: "#101218",
  elementBackground: "#15181d",
  elementHover: "#bfbdb60f",
  elementActive: "#bfbdb617",
  elementSelected: "#101218",
  ghostElementHover: "#bfbdb60f",
  ghostElementActive: "#bfbdb617",
  ghostElementSelected: "#101218",
  border: "#313336",
  borderVariant: "#1f2126",
  borderFocused: "#e6b45073",
  text: "#bfbdb6",
  textMuted: "#7c7c7a",
  textPlaceholder: "#737472",
  textDisabled: "#5e5e5f",
  textAccent: "#e6b450",
  icon: "#a8a6a1",
  iconMuted: "#737472",
  iconDisabled: "#5e5e5f",
  iconAccent: "#e6b450",
  error: "#d95757",
  errorBackground: "#d957571a",
  warning: "#ff8f40",
  warningBackground: "#ff8f401f",
  success: "#aad94c",
  successBackground: "#aad94c24",
  info: "#e6b450",
  infoBackground: "#e6b4501f",
  codeBlockBackground: "#00000040",
};

export const AYU_LIGHT: ThemeColors = {
  titleBarBackground: "#fcfcfc",
  titleBarInactiveBackground: "#f1f1f2",
  panelBackground: "#f6f6f6",
  editorBackground: "#fcfcfc",
  elevatedSurfaceBackground: "#fdfdfd",
  elementBackground: "#f6f6f6",
  elementHover: "#5c61660f",
  elementActive: "#5c616617",
  elementSelected: "#fdfdfd",
  ghostElementHover: "#5c61660f",
  ghostElementActive: "#5c616617",
  ghostElementSelected: "#fdfdfd",
  border: "#dedfe0",
  borderVariant: "#e9e9ea",
  borderFocused: "#b78a4973",
  text: "#5c6166",
  textMuted: "#6c7075",
  textPlaceholder: "#767a7e",
  textDisabled: "#8c8f93",
  textAccent: "#b78a49",
  icon: "#5c6166",
  iconMuted: "#7f8387",
  iconDisabled: "#8c8f93",
  iconAccent: "#b78a49",
  error: "#e65050",
  errorBackground: "#e650501a",
  warning: "#cb804a",
  warningBackground: "#cb804a1f",
  success: "#67a14e",
  successBackground: "#67a14e24",
  info: "#b78a49",
  infoBackground: "#b78a491f",
  codeBlockBackground: "#f6f7f7",
};

/** The colors a code block draws with, one per scope group. */
export interface SyntaxColors {
  comment: string;
  keyword: string;
  string: string;
  number: string;
  function: string;
  type: string;
  constant: string;
  operator: string;
  punctuation?: string;
  property: string;
  tag: string;
  attribute: string;
}

/** GitHub Dark, the palette the gpui build pairs with Ayu Dark. */
export const SYNTAX_DARK: SyntaxColors = {
  comment: "#8b949e",
  keyword: "#ff7b72",
  string: "#a5d6ff",
  number: "#79c0ff",
  function: "#d2a8ff",
  type: "#ffa657",
  constant: "#79c0ff",
  operator: "#ff7b72",
  property: "#79c0ff",
  tag: "#7ee787",
  attribute: "#79c0ff",
};

/** GitHub Light, paired with Ayu Light. */
export const SYNTAX_LIGHT: SyntaxColors = {
  comment: "#6e7781",
  keyword: "#cf222e",
  string: "#0a3069",
  number: "#0550ae",
  function: "#8250df",
  type: "#953800",
  constant: "#0550ae",
  operator: "#cf222e",
  property: "#0550ae",
  tag: "#116329",
  attribute: "#0550ae",
};

/** The semantic text and icon colors, as in Zed's `ui::Color`. */
export type Color =
  | "default"
  | "muted"
  | "placeholder"
  | "disabled"
  | "accent"
  | "error"
  | "warning"
  | "success";

/** The text color a `Color` names. */
export function colorOf(colors: ThemeColors, color: Color = "default"): string {
  switch (color) {
    case "muted":
      return colors.textMuted;
    case "placeholder":
      return colors.textPlaceholder;
    case "disabled":
      return colors.textDisabled;
    case "accent":
      return colors.textAccent;
    case "error":
      return colors.error;
    case "warning":
      return colors.warning;
    case "success":
      return colors.success;
    default:
      return colors.text;
  }
}

/** The icon color a `Color` names. */
export function iconColorOf(colors: ThemeColors, color: Color = "default"): string {
  switch (color) {
    case "muted":
      return colors.iconMuted;
    case "placeholder":
      return colors.iconDisabled;
    case "disabled":
      return colors.iconDisabled;
    case "accent":
      return colors.iconAccent;
    case "error":
      return colors.error;
    case "warning":
      return colors.warning;
    case "success":
      return colors.success;
    default:
      return colors.icon;
  }
}

/** Label sizes, in points, as the gpui build's `LabelSize`. */
export const LABEL_SIZE = { small: 12, medium: 13, large: 14 } as const;
export type LabelSize = keyof typeof LABEL_SIZE;

/** Icon sizes, in points, as the gpui build's `IconSize`. */
export const ICON_SIZE = { xsmall: 12, small: 14, medium: 16, large: 24 } as const;
export type IconSize = keyof typeof ICON_SIZE;

/** The height of the title bar, as `TITLE_BAR_HEIGHT` in the gpui build. */
export const TITLE_BAR_HEIGHT = 38;
