// The small pieces every screen is built from, matching `src/ui/` in the gpui
// build: the same heights, radii, gaps and colors, so the two front ends read
// as one app.

import { Text, View } from "nsh";
import {
  colorOf,
  iconColorOf,
  LABEL_SIZE,
  type Color,
  type LabelSize,
  type ThemeColors,
} from "../lib/theme";

/** A label: text at one of the app's sizes and colors. */
export function Label(props: {
  children?: any;
  size?: LabelSize;
  color?: Color;
  colors: ThemeColors;
  weight?: "400" | "500" | "600" | "700";
  truncate?: boolean;
  style?: Record<string, any>;
}) {
  const size = LABEL_SIZE[props.size ?? "medium"];
  return (
    <Text
      style={{
        fontSize: size,
        color: colorOf(props.colors, props.color),
        fontWeight: props.weight ?? "400",
        ...(props.truncate ? { numberOfLines: 1, textOverflow: "ellipsis" } : {}),
        ...props.style,
      }}
    >
      {props.children}
    </Text>
  );
}

/** A row of children, laid out left to right. */
export function HFlex(props: {
  children?: any;
  gap?: number;
  style?: Record<string, any>;
}) {
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: props.gap ?? 0, ...props.style }}>
      {props.children}
    </View>
  );
}

/** A column of children, laid out top to bottom. */
export function VFlex(props: {
  children?: any;
  gap?: number;
  style?: Record<string, any>;
}) {
  return (
    <View style={{ flexDirection: "column", gap: props.gap ?? 0, ...props.style }}>
      {props.children}
    </View>
  );
}

/** A dot in a status color: ready, stopped, working. */
export function Indicator(props: { color: string; size?: number }) {
  const size = props.size ?? 6;
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        backgroundColor: props.color,
      }}
    />
  );
}

/** A ring that turns while work is in flight. */
export function Spinner(props: { color: string; size?: number }) {
  const size = props.size ?? 12;
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        borderWidth: 1.5,
        borderColor: props.color,
        borderTopColor: "transparent",
        animationName: "spin",
        animationDuration: "900ms",
        animationIterationCount: "infinite",
        animationTimingFunction: "linear",
      }}
    />
  );
}

export type ButtonStyle = "filled" | "subtle" | "outlined" | "tinted-accent" | "tinted-error";
export type ButtonSize = "large" | "medium" | "default" | "compact";

const BUTTON_HEIGHT: Record<ButtonSize, number> = {
  large: 32,
  medium: 28,
  default: 22,
  compact: 18,
};

/** The background, hover and border a button style uses. */
function buttonColors(style: ButtonStyle, colors: ThemeColors) {
  switch (style) {
    case "filled":
      return {
        background: colors.elementBackground,
        hover: colors.elementHover,
        border: undefined,
      };
    case "outlined":
      return { background: "transparent", hover: colors.ghostElementHover, border: colors.border };
    case "tinted-accent":
      return {
        background: colors.infoBackground,
        hover: colors.infoBackground,
        border: colors.info,
      };
    case "tinted-error":
      return {
        background: colors.errorBackground,
        hover: colors.errorBackground,
        border: colors.error,
      };
    default:
      return { background: "transparent", hover: colors.ghostElementHover, border: undefined };
  }
}

/** A button: a label, an optional icon, and one action. */
export function Button(props: {
  label?: string;
  /** What a screen reader says for it, for a button drawn as an icon alone. */
  accessibilityLabel?: string;
  role?: "button" | "menuitem" | "tab" | "checkbox";
  icon?: any;
  style?: ButtonStyle;
  size?: ButtonSize;
  colors: ThemeColors;
  disabled?: boolean;
  selected?: boolean;
  fullWidth?: boolean;
  square?: boolean;
  onPress?: () => void;
}) {
  const style = props.style ?? "subtle";
  const height = BUTTON_HEIGHT[props.size ?? "default"];
  const palette = buttonColors(style, props.colors);
  const interactive = !props.disabled;
  const background = props.selected ? props.colors.elementSelected : palette.background;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        justifyContent: "center",
        gap: 4,
        height,
        width: props.square ? height : props.fullWidth ? "100%" : undefined,
        paddingHorizontal: props.square ? 0 : 8,
        borderRadius: 5,
        backgroundColor: background,
        borderWidth: palette.border ? 1 : 0,
        borderColor: palette.border,
        cursor: interactive ? "pointer" : "not-allowed",
        opacity: props.disabled ? 0.5 : 1,
      }}
      onPress={interactive ? props.onPress : undefined}
      accessible
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      role={props.role ?? "button"}
      accessibilityState={{ disabled: props.disabled === true, selected: props.selected === true }}
    >
      {props.icon}
      {props.label !== undefined ? (
        <Text style={{ fontSize: LABEL_SIZE.small, color: colorOf(props.colors) }}>
          {props.label}
        </Text>
      ) : null}
    </View>
  );
}

/** An icon-only button, square at the button height. */
export function IconButton(props: {
  icon: any;
  /** What a screen reader says for it, since it has no label of its own. */
  accessibilityLabel?: string;
  colors: ThemeColors;
  size?: ButtonSize;
  disabled?: boolean;
  selected?: boolean;
  onPress?: () => void;
}) {
  return (
    <Button
      icon={props.icon}
      accessibilityLabel={props.accessibilityLabel}
      colors={props.colors}
      size={props.size}
      square
      disabled={props.disabled}
      selected={props.selected}
      onPress={props.onPress}
    />
  );
}

/** A tooltip: the text shown for a control on hover. */
export function Tooltip(props: { text: string; colors: ThemeColors; children: any }) {
  return (
    <View style={{ flexDirection: "column" }}>
      {props.children}
    </View>
  );
}

/** A separator line. */
export function Divider(props: { colors: ThemeColors; vertical?: boolean }) {
  return (
    <View
      style={
        props.vertical
          ? { width: 1, alignSelf: "stretch", backgroundColor: props.colors.borderVariant }
          : { height: 1, width: "100%", backgroundColor: props.colors.borderVariant }
      }
    />
  );
}

/** A key hint, as in a menu row: ⌘K. */
export function KeyHint(props: { keys: string; colors: ThemeColors }) {
  return (
    <Text style={{ fontSize: 11, color: props.colors.textPlaceholder }}>{props.keys}</Text>
  );
}

/** A list row: a title, an optional detail, and what sits at its end. */
export function ListItem(props: {
  title: string;
  detail?: string;
  colors: ThemeColors;
  selected?: boolean;
  leading?: any;
  trailing?: any;
  onPress?: () => void;
}) {
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 8,
        height: 28,
        paddingHorizontal: 8,
        borderRadius: 5,
        backgroundColor: props.selected ? props.colors.ghostElementSelected : "transparent",
      }}
      onPress={props.onPress}
    >
      {props.leading}
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text
          style={{
            fontSize: LABEL_SIZE.small,
            color: props.selected ? props.colors.text : props.colors.textMuted,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
        >
          {props.title}
        </Text>
        {props.detail ? (
          <Text
            style={{
              fontSize: 11,
              color: props.colors.textPlaceholder,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {props.detail}
          </Text>
        ) : null}
      </View>
      {props.trailing}
    </View>
  );
}
