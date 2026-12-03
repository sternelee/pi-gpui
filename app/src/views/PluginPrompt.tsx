// What a plugin asks the user inside a tool call: a text field, or a form of
// questions. The answer goes to the plugin, never to the transcript, so a
// secret typed here stays out of it.

import { Scroll, Text, View } from "nsh";
import { ICONS } from "../ui/icons";
import { Image } from "nsh";
import { LABEL_SIZE, type ThemeColors } from "../lib/theme";

/** One option a form question offers. */
export interface FormOption {
  label: string;
  description?: string;
}

/** One question of a form. */
export interface FormQuestion {
  id: string;
  title: string;
  description?: string;
  /** Several options can be picked. */
  multiple: boolean;
  /** The user can type an answer of their own. */
  allowText: boolean;
  /** The form does not move on until this question has an answer. */
  required: boolean;
  placeholder: string;
  options: FormOption[];
}

/** A question a plugin is waiting on. */
export interface Prompt {
  pluginId: string;
  id: string;
  callId: string;
  title: string;
  description?: string;
  placeholder: string;
  submitLabel: string;
  /** Typed text is shown as dots. */
  secret: boolean;
  form?: { questions: FormQuestion[] };
}

/** What the user gave for one question. */
export interface FormAnswer {
  /** Picked options, ascending. */
  selected: number[];
  text: string;
}

/** A small button in the card. */
function CardButton(props: {
  label: string;
  colors: ThemeColors;
  filled?: boolean;
  disabled?: boolean;
  onPress: () => void;
}) {
  const colors = props.colors;
  return (
    <View
      style={{
        height: 22,
        paddingHorizontal: 8,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 5,
        backgroundColor: props.filled ? colors.elementBackground : "transparent",
        borderWidth: props.filled ? 0 : 1,
        borderColor: colors.border,
        cursor: props.disabled ? "not-allowed" : "pointer",
        opacity: props.disabled ? 0.5 : 1,
      }}
      onPress={props.disabled ? undefined : props.onPress}
    >
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{props.label}</Text>
    </View>
  );
}

/** A text field, as the card draws it: dots when the answer is a secret. */
function PromptField(props: {
  colors: ThemeColors;
  value: string;
  placeholder: string;
  secret: boolean;
  revealed: boolean;
  onChange: (text: string) => void;
  onSubmit: () => void;
}) {
  const colors = props.colors;
  const shown = props.secret && !props.revealed ? "•".repeat(props.value.length) : props.value;
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: 4,
        height: 28,
        paddingHorizontal: 8,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.borderFocused,
        backgroundColor: colors.editorBackground,
      }}
    >
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text
          style={{
            fontSize: LABEL_SIZE.small,
            color: props.value.length > 0 ? colors.text : colors.textPlaceholder,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
        >
          {props.value.length > 0 ? shown : props.placeholder}
        </Text>
      </View>
      {props.secret ? (
        <View
          style={{ width: 16, height: 16, alignItems: "center", justifyContent: "center", cursor: "pointer" }}
          onPress={() => props.onChange(props.value)}
        >
          <Image
            src={props.revealed ? ICONS.EyeOff : ICONS.Eye}
            style={{ width: 12, height: 12, tintColor: colors.iconMuted }}
          />
        </View>
      ) : null}
    </View>
  );
}

/** One question of a form: its options, and a field when it takes text. */
function QuestionView(props: {
  colors: ThemeColors;
  question: FormQuestion;
  answer: FormAnswer;
  onSelect: (option: number) => void;
  onText: (text: string) => void;
}) {
  const colors = props.colors;
  const question = props.question;
  return (
    <View style={{ gap: 4 }}>
      <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{question.title}</Text>
      {question.description ? (
        <Text style={{ fontSize: 11, color: colors.textMuted }}>{question.description}</Text>
      ) : null}
      {question.options.map((option, index) => {
        const picked = props.answer.selected.includes(index);
        return (
          <View
            style={{
              flexDirection: "row",
              alignItems: "flex-start",
              gap: 6,
              paddingHorizontal: 6,
              paddingVertical: 4,
              borderRadius: 4,
              cursor: "pointer",
              backgroundColor: picked ? colors.ghostElementSelected : "transparent",
            }}
            onPress={() => props.onSelect(index)}
          >
            <View
              style={{
                width: 12,
                height: 12,
                marginTop: 2,
                borderRadius: question.multiple ? 3 : 6,
                borderWidth: 1,
                borderColor: picked ? colors.textAccent : colors.border,
                backgroundColor: picked ? colors.textAccent : "transparent",
              }}
            />
            <View style={{ flex: 1, minWidth: 0 }}>
              <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{option.label}</Text>
              {option.description ? (
                <Text style={{ fontSize: 11, color: colors.textMuted }}>
                  {option.description}
                </Text>
              ) : null}
            </View>
          </View>
        );
      })}
      {question.allowText ? (
        <View
          style={{
            height: 26,
            paddingHorizontal: 8,
            justifyContent: "center",
            borderRadius: 5,
            borderWidth: 1,
            borderColor: colors.border,
            backgroundColor: colors.editorBackground,
          }}
        >
          <Text
            style={{
              fontSize: LABEL_SIZE.small,
              color: props.answer.text.length > 0 ? colors.text : colors.textPlaceholder,
              numberOfLines: 1,
            }}
          >
            {props.answer.text.length > 0 ? props.answer.text : question.placeholder}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

/** The card: a plugin's question, its field or form, and the buttons. */
export function PluginPromptCard(props: {
  colors: ThemeColors;
  prompt: Prompt;
  /** The text typed into a `prompt.input`. */
  value: string;
  /** Whether a secret is shown as itself. */
  revealed: boolean;
  /** The answers of a `prompt.form`, one per question. */
  answers: FormAnswer[];
  onChange: (text: string) => void;
  onReveal: () => void;
  onSelect: (question: number, option: number) => void;
  onAnswerText: (question: number, text: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const colors = props.colors;
  const prompt = props.prompt;
  // A form cannot be submitted until its required questions have an answer.
  const formReady =
    !prompt.form ||
    prompt.form.questions.every((question, index) => {
      if (!question.required) return true;
      const answer = props.answers[index];
      return (
        answer !== undefined &&
        (answer.selected.length > 0 || (question.allowText && answer.text.trim().length > 0))
      );
    });
  const canSubmit = prompt.form ? formReady : props.value.trim().length > 0;
  return (
    <View
      style={{
        gap: 8,
        padding: 10,
        borderRadius: 5,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.editorBackground,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "flex-start", gap: 6 }}>
        <View style={{ paddingTop: 2 }}>
          <Image
            src={prompt.secret ? ICONS.EyeOff : ICONS.Info}
            style={{ width: 12, height: 12, tintColor: colors.iconMuted }}
          />
        </View>
        <View style={{ flex: 1, minWidth: 0, gap: 2 }}>
          <Text style={{ fontSize: LABEL_SIZE.small, color: colors.text }}>{prompt.title}</Text>
          {prompt.description ? (
            <Text style={{ fontSize: 11, color: colors.textMuted }}>{prompt.description}</Text>
          ) : null}
        </View>
      </View>

      {prompt.form ? (
        <Scroll style={{ maxHeight: 240, gap: 10 }}>
          {prompt.form.questions.map((question, index) => (
            <QuestionView
              colors={colors}
              question={question}
              answer={props.answers[index] ?? { selected: [], text: "" }}
              onSelect={(option) => props.onSelect(index, option)}
              onText={(text) => props.onAnswerText(index, text)}
            />
          ))}
        </Scroll>
      ) : (
        <PromptField
          colors={colors}
          value={props.value}
          placeholder={prompt.placeholder}
          secret={prompt.secret}
          revealed={props.revealed}
          onChange={props.onChange}
          onSubmit={props.onSubmit}
        />
      )}

      <View style={{ flexDirection: "row", alignItems: "center", gap: 6 }}>
        <CardButton
          label={prompt.submitLabel}
          colors={colors}
          filled
          disabled={!canSubmit}
          onPress={props.onSubmit}
        />
        <CardButton label="Cancel" colors={colors} onPress={props.onCancel} />
      </View>
    </View>
  );
}
