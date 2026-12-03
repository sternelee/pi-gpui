// The app's icons, the same 41 SVGs the gpui build draws (`assets/icons/`),
// imported as assets and tinted with the theme's icon color.

import { Image, View } from "nsh";
import { ICON_SIZE, iconColorOf, type Color, type IconSize, type ThemeColors } from "../lib/theme";

import iArrowUp from "../../assets/icons/arrow_up.svg";
import iArchive from "../../assets/icons/archive.svg";
import iCheck from "../../assets/icons/check.svg";
import iChevronDown from "../../assets/icons/chevron_down.svg";
import iChevronRight from "../../assets/icons/chevron_right.svg";
import iClose from "../../assets/icons/close.svg";
import iCloseAll from "../../assets/icons/close_all.svg";
import iCompact from "../../assets/icons/compact.svg";
import iCopy from "../../assets/icons/copy.svg";
import iDash from "../../assets/icons/dash.svg";
import iDiff from "../../assets/icons/diff.svg";
import iEllipsis from "../../assets/icons/ellipsis.svg";
import iEye from "../../assets/icons/eye.svg";
import iEyeOff from "../../assets/icons/eye_off.svg";
import iFile from "../../assets/icons/file.svg";
import iFolder from "../../assets/icons/folder.svg";
import iFork from "../../assets/icons/fork.svg";
import iFolderOpen from "../../assets/icons/folder_open.svg";
import iGear from "../../assets/icons/gear.svg";
import iInfo from "../../assets/icons/info.svg";
import iInfoCircle from "../../assets/icons/info_circle.svg";
import iLoadCircle from "../../assets/icons/load_circle.svg";
import iMaximize from "../../assets/icons/maximize.svg";
import iWide from "../../assets/icons/wide.svg";
import iListTree from "../../assets/icons/list_tree.svg";
import iMessage from "../../assets/icons/message.svg";
import iMicrophone from "../../assets/icons/microphone.svg";
import iPanelLeft from "../../assets/icons/panel_left.svg";
import iPanelRight from "../../assets/icons/panel_right.svg";
import iPencil from "../../assets/icons/pencil.svg";
import iPlus from "../../assets/icons/plus.svg";
import iRefresh from "../../assets/icons/refresh.svg";
import iRestore from "../../assets/icons/restore.svg";
import iSearch from "../../assets/icons/search.svg";
import iSparkle from "../../assets/icons/sparkle.svg";
import iStop from "../../assets/icons/stop.svg";
import iTerminal from "../../assets/icons/terminal.svg";
import iTextSize from "../../assets/icons/text_size.svg";
import iTool from "../../assets/icons/tool.svg";
import iTrash from "../../assets/icons/trash.svg";
import iWarning from "../../assets/icons/warning.svg";

/** Every icon the app draws, by the name the gpui build uses. */
export const ICONS = {
  ArrowUp: iArrowUp,
  Archive: iArchive,
  Check: iCheck,
  ChevronDown: iChevronDown,
  ChevronRight: iChevronRight,
  Close: iClose,
  CloseAll: iCloseAll,
  Compact: iCompact,
  Copy: iCopy,
  Dash: iDash,
  Diff: iDiff,
  Ellipsis: iEllipsis,
  Eye: iEye,
  EyeOff: iEyeOff,
  File: iFile,
  Folder: iFolder,
  Fork: iFork,
  FolderOpen: iFolderOpen,
  Gear: iGear,
  Info: iInfo,
  InfoCircle: iInfoCircle,
  LoadCircle: iLoadCircle,
  Maximize: iMaximize,
  Wide: iWide,
  ListTree: iListTree,
  Message: iMessage,
  Microphone: iMicrophone,
  PanelLeft: iPanelLeft,
  PanelRight: iPanelRight,
  Pencil: iPencil,
  Plus: iPlus,
  Refresh: iRefresh,
  Restore: iRestore,
  Search: iSearch,
  Sparkle: iSparkle,
  Stop: iStop,
  Terminal: iTerminal,
  TextSize: iTextSize,
  Tool: iTool,
  Trash: iTrash,
  Warning: iWarning,
} as const;

export type IconName = keyof typeof ICONS;

/** An icon at one of the app's sizes, in a theme color. */
export function Icon(props: {
  name: IconName;
  colors: ThemeColors;
  size?: IconSize;
  color?: Color;
}) {
  const size = ICON_SIZE[props.size ?? "medium"];
  return (
    <Image
      src={ICONS[props.name]}
      style={{
        width: size,
        height: size,
        tintColor: iconColorOf(props.colors, props.color),
        objectFit: "contain",
      }}
    />
  );
}

/** A spinner: the app's `Spinner`, a ring that turns. */
export function Spinner(props: { colors: ThemeColors; size?: IconSize; color?: Color }) {
  const size = ICON_SIZE[props.size ?? "xsmall"];
  return (
    <View
      style={{
        width: size,
        height: size,
        borderRadius: size / 2,
        borderWidth: 1.5,
        borderColor: iconColorOf(props.colors, props.color ?? "accent"),
        borderTopColor: "transparent",
        animationName: "spin",
        animationDuration: "900ms",
        animationIterationCount: "infinite",
        animationTimingFunction: "linear",
      }}
    />
  );
}
