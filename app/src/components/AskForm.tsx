import { useState } from "react";
import { useT } from "../i18n";
import type { FormAnswer, Question } from "../lib/api";

/** Whether `answer` answers `question` (as `FormAnswer::fits` in crates/duolo-core/src/event.rs). */
export function answerFits(question: Question, answer: FormAnswer): boolean {
  const picked = answer.picked ?? [];
  const words = (answer.text ?? "").trim() !== "";
  const optionsFit =
    new Set(picked).size === picked.length &&
    picked.every((i) => i >= 0 && i < question.options.length) &&
    (question.multi || picked.length <= 1);
  const wordsFit = !words || question.other || question.options.length === 0;
  return optionsFit && wordsFit && (words || picked.length > 0 || !!question.textInput);
}

/** Picks `i` (multi-select: ticks or unticks it); a single choice drops the words written instead. */
export function toggled(question: Question, answer: FormAnswer, i: number): FormAnswer {
  const picked = answer.picked ?? [];
  if (question.multi) {
    return { ...answer, picked: picked.includes(i) ? picked.filter((p) => p !== i) : [...picked, i].sort((a, b) => a - b) };
  }
  return { picked: picked[0] === i ? [] : [i], text: "" };
}

/** Words written for a single choice stand instead of a picked option. */
export function written(question: Question, answer: FormAnswer, text: string): FormAnswer {
  return question.multi ? { ...answer, text } : { picked: text.trim() ? [] : answer.picked, text };
}

/**
 * A form the agent asks in chat mode (several questions, some multi-select, own words): filled in here, then
 * sent all at once. `onSend` resolves false when it didn't go (the form stays as filled).
 */
export function AskForm({ questions, onSend }: { questions: Question[]; onSend: (answers: FormAnswer[]) => Promise<boolean> }) {
  const t = useT();
  const [answers, setAnswers] = useState<FormAnswer[]>(() => questions.map((q) => ({ text: q.textInput?.prefill ?? "" })));
  const [sending, setSending] = useState(false);
  const set = (n: number, answer: FormAnswer) => setAnswers((all) => all.map((a, i) => (i === n ? answer : a)));
  const ready = questions.every((q, i) => answerFits(q, answers[i] ?? {}));
  const send = async () => {
    setSending(true);
    const sent = await onSend(answers.map((a, i) => ({ picked: a.picked ?? [], text: questions[i].textInput ? a.text ?? "" : (a.text ?? "").trim() })));
    if (!sent) setSending(false);
  };
  return (
    <div className="ask-form">
      {questions.map((q, n) => {
        const answer = answers[n] ?? {};
        return (
          <fieldset key={n} className="ask-form-question" disabled={sending}>
            {q.header && <legend className="ask-form-header">{q.header}</legend>}
            <div className="ask-form-text">{q.question}</div>
            {q.multi && <div className="ask-form-hint">{t("chat.form.pickAny")}</div>}
            {q.options.map((option, i) => (
              <label key={i} className="ask-form-option">
                <input
                  type={q.multi ? "checkbox" : "radio"}
                  name={`ask-form-${n}`}
                  checked={(answer.picked ?? []).includes(i)}
                  onChange={() => set(n, toggled(q, answer, i))}
                />
                <span>
                  <span className="ask-form-label">{option.label}</span>
                  {option.description && <span className="ask-form-description">{option.description}</span>}
                </span>
              </label>
            ))}
            {q.textInput?.multiline ? (
              <textarea
                className="input ask-form-other"
                rows={5}
                aria-label={q.question}
                placeholder={q.textInput.placeholder}
                value={answer.text ?? ""}
                onChange={(e) => set(n, written(q, answer, e.target.value))}
              />
            ) : (q.other || q.options.length === 0) && (
              <input
                className="input ask-form-other"
                type={q.secret ? "password" : "text"}
                autoComplete="off"
                aria-label={q.question}
                placeholder={q.textInput?.placeholder || (q.options.length === 0 ? t("chat.form.answer") : t("chat.form.other"))}
                value={answer.text ?? ""}
                onChange={(e) => set(n, written(q, answer, e.target.value))}
              />
            )}
          </fieldset>
        );
      })}
      <div>
        <button className="btn primary" disabled={!ready || sending} onClick={() => void send()}>
          {t("chat.form.send")}
        </button>
      </div>
    </div>
  );
}
