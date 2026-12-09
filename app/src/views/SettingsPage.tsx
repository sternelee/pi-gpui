// The settings page: a sidebar of sections on the left, the selected one's rows
// on the right. Matches `render_settings_page` in `src/hub.rs`.

import { Scroll, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Icon } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

const SECTIONS = ["Appearance", "Fonts", "Plugins", "Extensions", "About"] as const;
export type SettingsSection = (typeof SECTIONS)[number];

/** The icon each section shows, as `SettingsSection::icon`. */
const SECTION_ICON: Record<SettingsSection, "Eye" | "TextSize" | "Tool" | "Sparkle" | "InfoCircle"> = {
  Appearance: "Eye",
  Fonts: "TextSize",
  Plugins: "Tool",
  Extensions: "Sparkle",
  About: "InfoCircle",
};

/** One line under the section's heading, as `SettingsSection::description`. */const DESCRIPTIONS: Record<SettingsSection, string> = {
  Appearance: "The theme, and the themes of your own that sit beside it.",
  Fonts: "The interface font, and the size and font of code.",
  Plugins: "The installed plugins: their commands, and the settings they declare.",
  Extensions: "octet's extension bundles: what is installed, and what can be.",
  About: "The settings file, where it lives, and this build.",
};

/** A row: what it does on the left, the control on the right. */
function Row(props: { title: string; description: string; colors: ThemeColors; children?: any }) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 24,
        paddingVertical: 12,
        borderBottomWidth: 1,
        borderBottomColor: colors.borderVariant,
      }}
    >
      <View style={{ flex: 1, minWidth: 160, gap: 2 }}>
        <Text style={{ fontSize: LABEL_SIZE.medium, color: colors.text }}>{props.title}</Text>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
          {props.description}
        </Text>
      </View>
      <View style={{ minWidth: 0 }}>{props.children}</View>
    </View>
  );
}

/** A heading above a group of rows. */
function Group(props: { title: string; colors: ThemeColors }) {
  return (
    <View style={{ paddingTop: 24, paddingBottom: 4 }}>
      <Text
        style={{
          fontSize: LABEL_SIZE.small,
          fontWeight: "500",
          color: props.colors.textPlaceholder,
        }}
      >
        {props.title}
      </Text>
    </View>
  );
}

/** A segmented control, as in Zed's settings. */
function Segmented(props: {
  options: readonly string[];
  selected: string;
  colors: ThemeColors;
  onSelect: (value: string) => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexDirection: "row",
        padding: 2,
        gap: 2,
        borderRadius: 7,
        borderWidth: 1,
        borderColor: colors.borderVariant,
        backgroundColor: colors.elementBackground,
      }}
    >
      {props.options.map((option) => {
        const selected = props.selected === option;
        return (
          <View
            style={{
              height: 24,
              paddingHorizontal: 10,
              alignItems: "center",
              justifyContent: "center",
              borderRadius: 5,
              borderWidth: 1,
              borderColor: selected ? colors.border : "transparent",
              backgroundColor: selected ? colors.elevatedSurfaceBackground : "transparent",
              cursor: "pointer",
            }}
            onPress={() => props.onSelect(option)}
          >
            <Text
              style={{
                fontSize: LABEL_SIZE.small,
                color: selected ? colors.text : colors.textMuted,
              }}
            >
              {option}
            </Text>
          </View>
        );
      })}
    </View>
  );
}

/** A stepper: − value +, as the font sizes use. */
function Stepper(props: {
  value: number;
  colors: ThemeColors;
  suffix?: string;
  onStep: (delta: number) => void;
}) {
  const colors = props.colors;
  const button = (label: string, delta: number) => (
    <View
      style={{
        width: 24,
        height: 24,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.border,
        cursor: "pointer",
      }}
      onPress={() => props.onStep(delta)}
    >
      <Text style={{ fontSize: LABEL_SIZE.medium, color: colors.text }}>{label}</Text>
    </View>
  );
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 4 }}>
      {button("−", -1)}
      <View style={{ width: 44, alignItems: "center" }}>
        <Text style={{ fontSize: LABEL_SIZE.medium, color: colors.text }}>
          {props.value}
          {props.suffix ?? ""}
        </Text>
      </View>
      {button("+", 1)}
    </View>
  );
}

/** A small button in a row: Install, Update, Remove. */
function ActionButton(props: { label: string; colors: ThemeColors; onPress: () => void }) {
  const colors = props.colors;
  return (
    <View
      style={{
        height: 22,
        paddingHorizontal: 8,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.border,
        cursor: "pointer",
      }}
      onPress={props.onPress}
    >
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{props.label}</Text>
    </View>
  );
}

/** A value the page only reports: a path, a version. */
function Value(props: { text: string; colors: ThemeColors }) {
  return (
    <Text style={{ fontSize: LABEL_SIZE.small, color: props.colors.textMuted }}>
      {props.text}
    </Text>
  );
}

/** A setting a plugin declares, as the control its kind asks for. Each of them
 * writes the value back the moment it changes, as the settings file does. */
function PluginControl(props: {
  setting: PluginSetting;
  value: unknown;
  colors: ThemeColors;
  onChange: (value: unknown) => void;
}) {
  const colors = props.colors;
  const kind = props.setting.kind;
  const testID = `plugin-${props.setting.pluginId}-${props.setting.key}`;
  if (kind.type === "toggle") {
    return (
      <Segmented
        options={["Off", "On"]}
        selected={props.value === true ? "On" : "Off"}
        colors={colors}
        onSelect={(choice) => props.onChange(choice === "On")}
      />
    );
  }
  if (kind.type === "choice") {
    return (
      <Segmented
        options={kind.options ?? []}
        selected={typeof props.value === "string" ? props.value : ""}
        colors={colors}
        onSelect={(choice) => props.onChange(choice)}
      />
    );
  }
  if (kind.type === "number") {
    const value = typeof props.value === "number" ? props.value : 0;
    const min = kind.min ?? Number.NEGATIVE_INFINITY;
    const max = kind.max ?? Number.POSITIVE_INFINITY;
    return (
      <Stepper
        value={value}
        colors={colors}
        onStep={(delta) => props.onChange(Math.min(max, Math.max(min, value + delta)))}
      />
    );
  }
  return (
    <Input
      testID={testID}
      value={typeof props.value === "string" ? props.value : ""}
      placeholder="Not set"
      onChange={(event: { value: string }) => props.onChange(event.value)}
      onSubmit={() => {}}
      style={{
        width: 220,
        height: 24,
        paddingHorizontal: 6,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.elementBackground,
        fontSize: LABEL_SIZE.small,
        color: colors.text,
        placeholderColor: colors.textPlaceholder,
        caretColor: colors.textAccent,
      }}
    />
  );
}

export interface ExtensionBundle {
  id: string;
  version: string;
  requiresOctet: string;
  source: string;
}

export interface OfficialBundle {
  id: string;
  summary: string;
  installed: boolean;
}

/** A setting a plugin declares. */
export interface PluginSetting {
  key: string;
  pluginId: string;
  title: string;
  description: string;
  kind: { type: string; min?: number; max?: number; options?: string[] };
  default: unknown;
}

/** A command a plugin declares: the composer runs it, and so does this page. */
export interface PluginCommand {
  id: string;
  pluginId: string;
  title: string;
  keybinding?: string;
}

/** Where an update stands, as the updater's status names it. */
export interface UpdateState {
  state: "idle" | "checking" | "downloading" | "ready" | "failed";
  version?: string;
  message?: string;
  /** Whether this build is an installed app, the only thing that can take an update. */
  installed?: boolean;
}

/** The update row's line, by state: what the user should know it is doing. */
function updateDescription(update: UpdateState): string {
  switch (update.state) {
    case "checking":
      return "Asking this repository's releases for something newer.";
    case "downloading":
      return `Downloading ${update.version ?? ""}…`;
    case "ready":
      return `Pi GPUI ${update.version ?? ""} is downloaded; restart to use it.`;
    default:
      return "No update is waiting.";
  }
}

export interface SettingsState {
  theme: string;
  uiFont: string;
  agentSize: number;
  codeFont: string;
  codeSize: number;
  settingsPath: string;
  dataDirectory: string;
  appVersion: string;
  octetVersion: string;
  pluginCount: number;
  /** octet's installed bundles, and the ones it offers. */
  installedExtensions: ExtensionBundle[];
  officialExtensions: OfficialBundle[];
  /** The settings the installed plugins declare. */
  pluginSettings: PluginSetting[];
  /** The commands they declare. */
  pluginCommands: PluginCommand[];
  /** What the settings file holds for them, by `<plugin>.<key>`. */
  pluginValues: Record<string, unknown>;
  /** Manifests that could not be read. */
  pluginErrors: string[];
}

export function SettingsPage(props: {
  colors: ThemeColors;
  section: SettingsSection;
  state: SettingsState;
  error?: string;
  onSelectSection: (section: SettingsSection) => void;
  onSetTheme: (theme: string) => void;
  onStepAgentSize: (delta: number) => void;
  onStepCodeSize: (delta: number) => void;
  onOpenSettingsFile: () => void;
  /** Where an update stands, and whether this build can take one. */
  update: UpdateState;
  updatable: boolean;
  /** Asks the repository's releases for a newer app. */
  onCheckForUpdates: () => void;
  /** Starts the staged update in place of this build. */
  onRestartToUpdate: () => void;
  onExtensionAction: (action: string, id: string) => void;
  /** Writes one of a plugin's settings, by `<plugin>.<key>`. */
  onPluginValue: (key: string, value: unknown) => void;
  /** Runs a command a plugin declares. */
  onRunPluginCommand: (id: string) => void;
  /** Opens the folder the plugins live in. */
  onOpenPluginsFolder: () => void;
  onClose: () => void;
}) {
  const colors = props.colors;
  const state = props.state;

  const body = () => {
    switch (props.section) {
      case "Appearance":
        return (
          <>
            <Group title="THEME" colors={colors} />
            <Row
              title="Theme"
              description="Follows the system, or one of the themes below."
              colors={colors}
            >
              <Segmented
                options={["System", "Ayu Light", "Ayu Dark"]}
                selected={state.theme}
                colors={colors}
                onSelect={props.onSetTheme}
              />
            </Row>
            <Row
              title="Custom themes"
              description={`JSON files in ${state.dataDirectory}/themes. Six colors are enough; Zed themes work too.`}
              colors={colors}
            >
              <Value text="Themes folder" colors={colors} />
            </Row>
          </>
        );

      case "Fonts":
        return (
          <>
            <Group title="INTERFACE" colors={colors} />
            <Row
              title="Interface font"
              description='Font family of the whole interface. ".SystemUIFont" is the system font.'
              colors={colors}
            >
              <Value text={state.uiFont} colors={colors} />
            </Row>
            <Row
              title="Agent text size"
              description="Text size of messages and answers."
              colors={colors}
            >
              <Stepper
                value={state.agentSize}
                suffix=" px"
                colors={colors}
                onStep={props.onStepAgentSize}
              />
            </Row>
            <Group title="CODE" colors={colors} />
            <Row
              title="Code font"
              description="Font of code blocks, tool output and inline code."
              colors={colors}
            >
              <Value text={state.codeFont} colors={colors} />
            </Row>
            <Row
              title="Code size"
              description="Text size of code blocks and tool output."
              colors={colors}
            >
              <Stepper
                value={state.codeSize}
                suffix=" px"
                colors={colors}
                onStep={props.onStepCodeSize}
              />
            </Row>
          </>
        );

      case "Plugins": {
        const byPlugin = new Map<string, PluginSetting[]>();
        for (const setting of state.pluginSettings) {
          const list = byPlugin.get(setting.pluginId) ?? [];
          list.push(setting);
          byPlugin.set(setting.pluginId, list);
        }
        const ids = [
          ...new Set([
            ...byPlugin.keys(),
            ...state.pluginCommands.map((command) => command.pluginId),
          ]),
        ];
        const pluginsDirectory = `${state.dataDirectory}/plugins`;
        return (
          <>
            <Group title="PLUGINS" colors={colors} />
            {ids.length === 0 ? (
              <Row
                title="No plugins installed"
                description={`Plugins go in ${pluginsDirectory}, each a folder with a plugin.json.`}
                colors={colors}
              >
                <ActionButton
                  label="Open folder"
                  colors={colors}
                  onPress={props.onOpenPluginsFolder}
                />
              </Row>
            ) : (
              ids.map((pluginId) => (
                <>
                  <Group title={pluginId.toUpperCase()} colors={colors} />
                  {state.pluginCommands
                    .filter((command) => command.pluginId === pluginId)
                    .map((command) => (
                      <Row
                        title={command.title}
                        description={
                          command.keybinding ? `Command, ${command.keybinding}` : "Command"
                        }
                        colors={colors}
                      >
                        <ActionButton
                          label="Run"
                          colors={colors}
                          onPress={() => props.onRunPluginCommand(command.id)}
                        />
                      </Row>
                    ))}
                  {(byPlugin.get(pluginId) ?? []).map((setting) => {
                    const key = `${setting.pluginId}.${setting.key}`;
                    return (
                      <Row
                        title={setting.title}
                        description={setting.description || setting.key}
                        colors={colors}
                      >
                        <PluginControl
                          setting={setting}
                          value={state.pluginValues[key] ?? setting.default}
                          colors={colors}
                          onChange={(value) => props.onPluginValue(key, value)}
                        />
                      </Row>
                    );
                  })}
                </>
              ))
            )}
            <Group title="FOLDER" colors={colors} />
            <Row
              title="Plugins folder"
              description={pluginsDirectory}
              colors={colors}
            >
              <ActionButton
                label="Open"
                colors={colors}
                onPress={props.onOpenPluginsFolder}
              />
            </Row>
            {state.pluginErrors.length > 0 ? (
              <>
                <Group title="NOT LOADED" colors={colors} />
                {state.pluginErrors.map((error) => (
                  <Row title="A plugin could not be read" description={error} colors={colors}>
                    <Value text="" colors={colors} />
                  </Row>
                ))}
              </>
            ) : null}
          </>
        );
      }

      case "Extensions":
        return (
          <>
            <Group title="INSTALLED" colors={colors} />
            {state.installedExtensions.length === 0 ? (
              <Row
                title="No bundles installed"
                description={`octet ${state.octetVersion} runs without extensions.`}
                colors={colors}
              >
                <Value text="" colors={colors} />
              </Row>
            ) : (
              state.installedExtensions.map((bundle) => (
                <Row
                  title={bundle.id}
                  description={`${bundle.version} · needs octet ${bundle.requiresOctet}`}
                  colors={colors}
                >
                  <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
                    <ActionButton
                      label="Update"
                      colors={colors}
                      onPress={() => props.onExtensionAction("update", bundle.id)}
                    />
                    <ActionButton
                      label="Remove"
                      colors={colors}
                      onPress={() => props.onExtensionAction("remove", bundle.id)}
                    />
                  </View>
                </Row>
              ))
            )}
            <Group title="AVAILABLE" colors={colors} />
            {state.officialExtensions.map((bundle) => (
              <Row title={bundle.id} description={bundle.summary} colors={colors}>
                {bundle.installed ? (
                  <Value text="Installed" colors={colors} />
                ) : (
                  <ActionButton
                    label="Install"
                    colors={colors}
                    onPress={() => props.onExtensionAction("install", bundle.id)}
                  />
                )}
              </Row>
            ))}
          </>
        );

      case "About":
        return (
          <>
            <Group title="THIS BUILD" colors={colors} />
            <Row title="Pi GPUI" description="The app." colors={colors}>
              <Value text={state.appVersion} colors={colors} />
            </Row>
            <Row title="octet" description="The agent this app runs." colors={colors}>
              <Value text={state.octetVersion} colors={colors} />
            </Row>
            <Group title="UPDATES" colors={colors} />
            <Row
              title="Check for updates"
              description={
                props.updatable
                  ? "Looks at this repository's releases, and downloads a newer app beside this one.\n\nA check runs by itself every six hours; this one reports what it finds."
                  : "Updates work in the installed app. This build runs from the source tree."
              }
              colors={colors}
            >
              {props.update.state === "ready" ? (
                <ActionButton
                  label="Restart"
                  colors={colors}
                  onPress={props.onRestartToUpdate}
                />
              ) : (
                <ActionButton
                  label={
                    props.update.state === "checking" || props.update.state === "downloading"
                      ? "Checking…"
                      : "Check"
                  }
                  colors={colors}
                  onPress={props.onCheckForUpdates}
                />
              )}
            </Row>
            <Row title="Update" description={updateDescription(props.update)} colors={colors}>
              <Value text={props.update.version ?? ""} colors={colors} />
            </Row>
            <Group title="FILES" colors={colors} />
            <Row title="Settings file" description={state.settingsPath} colors={colors}>
              <View
                style={{
                  flexDirection: "row",
                  alignItems: "center",
                  gap: 4,
                  height: 22,
                  paddingHorizontal: 8,
                  borderRadius: 5,
                  backgroundColor: colors.elementBackground,
                  cursor: "pointer",
                }}
                onPress={props.onOpenSettingsFile}
              >
                <Icon name="File" colors={colors} size="xsmall" />
                <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>
                  Open settings.json
                </Text>
              </View>
            </Row>
            <Row
              title="Themes folder"
              description={`${state.dataDirectory}/themes`}
              colors={colors}
            >
              <Value text="JSON" colors={colors} />
            </Row>
          </>
        );
    }
  };

  return (
    <View
      style={{
        flex: 1,
        minHeight: 0,
        width: "100%",
        height: "100%",
        backgroundColor: colors.editorBackground,
      }}
    >
      {/* The header stays put; only the section scrolls. */}
      <View
        style={{
          flexShrink: 0,
          paddingHorizontal: 32,
          paddingTop: 28,
          paddingBottom: 16,
          gap: 4,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
          <Text style={{ flex: 1, fontSize: 20, fontWeight: "600", color: colors.text }}>
            Settings
          </Text>
          <IconButton
            icon={<Icon name="Close" colors={colors} size="xsmall" />}
            colors={colors}
            onPress={props.onClose}
          />
        </View>
        <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
          {DESCRIPTIONS[props.section]}
        </Text>
        {props.error ? (
          <View
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: 6,
              paddingHorizontal: 8,
              paddingVertical: 6,
              borderRadius: 5,
              backgroundColor: colors.errorBackground,
            }}
          >
            <Icon name="Warning" colors={colors} size="xsmall" color="error" />
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.error }}>{props.error}</Text>
          </View>
        ) : null}
      </View>

      <View style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
        {/* The sidebar: one entry per section, the selected one filled. */}
        <View
          style={{
            flexShrink: 0,
            width: 200,
            height: "100%",
            gap: 1,
            paddingHorizontal: 8,
            paddingVertical: 12,
            borderRightWidth: 1,
            borderRightColor: colors.borderVariant,
          }}
        >
          {SECTIONS.map((name) => {
            const selected = props.section === name;
            return (
              <View
                style={{
                  flexShrink: 0,
                  height: 28,
                  paddingHorizontal: 8,
                  gap: 8,
                  borderRadius: 5,
                  flexDirection: "row",
                  alignItems: "center",
                  cursor: "pointer",
                  backgroundColor: selected ? colors.ghostElementSelected : "transparent",
                }}
                onPress={() => props.onSelectSection(name)}
              >
                <Icon
                  name={SECTION_ICON[name]}
                  colors={colors}
                  size="xsmall"
                  color={selected ? "default" : "muted"}
                />
                <Text
                  style={{
                    fontSize: LABEL_SIZE.small,
                    color: selected ? colors.text : colors.textMuted,
                  }}
                >
                  {name}
                </Text>
              </View>
            );
          })}
        </View>

        {/* The selected section's rows. */}
        <Scroll
          style={{
            flex: 1,
            alignSelf: "stretch",
            minWidth: 200,
            minHeight: 200,
            paddingHorizontal: 32,
            paddingTop: 8,
            paddingBottom: 24,
          }}
        >
          {body()}
        </Scroll>
      </View>
    </View>
  );
}
