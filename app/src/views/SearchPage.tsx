// Session search: a field with its three toggles, a line saying what was found,
// and the matches grouped by session. Matches `render_search_page` in
// `src/hub/search.rs`.

import { Scroll, Text, View } from "nsh";
import { Icon, Spinner } from "../ui/icons";
import { IconButton } from "../ui/primitives";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** A toggle in the field: Aa, ab, .* */
function Toggle(props: {
  label: string;
  on: boolean;
  colors: ThemeColors;
  onPress: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        flexShrink: 0,
        height: 22,
        minWidth: 26,
        paddingHorizontal: 5,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 4,
        borderWidth: 1,
        cursor: "pointer",
        backgroundColor: props.on ? colors.elementSelected : "transparent",
        borderColor: props.on ? colors.border : "transparent",
      }}
      onPress={props.onPress}
    >
      <Text
        style={{
          fontSize: 12,
          fontWeight: "500",
          color: props.on ? colors.text : colors.textMuted,
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

export interface SearchMatch {
  /** The line, with the matched part marked. */
  before: string;
  match: string;
  after: string;
}

export interface SearchHit {
  sessionId: string;
  sessionTitle: string;
  project: string;
  matches: SearchMatch[];
}

export function SearchPage(props: {
  colors: ThemeColors;
  query: string;
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
  searching: boolean;
  error?: string;
  /** "12 matches in 3 sessions", once there are results. */
  summary?: string;
  hits: SearchHit[];
  selected?: string;
  onQueryChange: (text: string) => void;
  onToggleCase: () => void;
  onToggleWord: () => void;
  onToggleRegex: () => void;
  onOpenHit: (sessionId: string) => void;
  onClose: () => void;
}) {
  const colors = props.colors;
  return (
    <View style={{ flex: 1, minHeight: 0, width: "100%", backgroundColor: colors.editorBackground }}>
      <View style={{ flexShrink: 0, paddingHorizontal: 24, paddingTop: 20, paddingBottom: 12, gap: 8 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
          <Text style={{ flex: 1, fontSize: 18, fontWeight: "600", color: colors.text }}>
            Search
          </Text>
          <IconButton
            icon={<Icon name="Close" colors={colors} size="xsmall" />}
            colors={colors}
            onPress={props.onClose}
          />
        </View>

        {/* The field: the icon, the text, then the three toggles. */}
        <View
          style={{
            flexDirection: "row",
            alignItems: "center",
            gap: 4,
            paddingLeft: 10,
            paddingRight: 4,
            paddingVertical: 4,
            borderRadius: 6,
            borderWidth: 1,
            borderColor: colors.border,
            backgroundColor: colors.editorBackground,
          }}
        >
          <Icon name="Search" colors={colors} size="small" color="muted" />
          <View style={{ flex: 1, minWidth: 0 }}>
            <Text
              style={{
                fontSize: 14,
                color: props.query.length > 0 ? colors.text : colors.textPlaceholder,
              }}
            >
              {props.query.length > 0 ? props.query : "Search sessions"}
            </Text>
          </View>
          <Toggle label="Aa" on={props.caseSensitive} colors={colors} onPress={props.onToggleCase} />
          <Toggle label="ab" on={props.wholeWord} colors={colors} onPress={props.onToggleWord} />
          <Toggle label=".*" on={props.regex} colors={colors} onPress={props.onToggleRegex} />
        </View>

        {/* What was found, or what the field does. */}
        <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
          {props.error ? (
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.error }}>
              Invalid regular expression: {props.error}
            </Text>
          ) : props.query.length === 0 ? (
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
              Searches what you wrote and what the agent answered, in the sessions of every project
              in the sidebar. Tool output isn't searched.
            </Text>
          ) : props.searching ? (
            <>
              <Spinner colors={colors} size="xsmall" />
              <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>Searching</Text>
            </>
          ) : props.summary ? (
            <Text style={{ fontSize: LABEL_SIZE.small, color: colors.textMuted }}>
              {props.summary}
            </Text>
          ) : null}
        </View>
      </View>

      <Scroll style={{ flex: 1, minHeight: 0, paddingHorizontal: 24, paddingBottom: 24 }}>
        {props.hits.map((hit) => (
          <View style={{ flexDirection: "column", marginBottom: 12 }}>
            {/* The session the matches are in. */}
            <View
              style={{
                flexDirection: "row",
                alignItems: "center",
                gap: 6,
                paddingVertical: 6,
                cursor: "pointer",
              }}
              onPress={() => props.onOpenHit(hit.sessionId)}
            >
              <Icon name="Message" colors={colors} size="xsmall" color="muted" />
              <Text
                style={{
                  fontSize: LABEL_SIZE.small,
                  fontWeight: "500",
                  color: colors.text,
                  numberOfLines: 1,
                }}
              >
                {hit.sessionTitle}
              </Text>
              <Text style={{ fontSize: 11, color: colors.textPlaceholder }}>{hit.project}</Text>
            </View>
            {hit.matches.map((match, index) => (
              <View
                style={{
                  flexDirection: "row",
                  flexWrap: "wrap",
                  paddingLeft: 20,
                  paddingVertical: 3,
                  borderRadius: 4,
                  backgroundColor:
                    `${hit.sessionId}:${index}` === props.selected
                      ? colors.ghostElementSelected
                      : "transparent",
                }}
              >
                <Text style={{ fontSize: 12, color: colors.textMuted }}>{match.before}</Text>
                <Text
                  style={{
                    fontSize: 12,
                    color: colors.text,
                    backgroundColor: colors.textAccent,
                  }}
                >
                  {match.match}
                </Text>
                <Text style={{ fontSize: 12, color: colors.textMuted }}>{match.after}</Text>
              </View>
            ))}
          </View>
        ))}
      </Scroll>
    </View>
  );
}
