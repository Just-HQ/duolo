//! An agent's questions to the user in its terminal, as a form (Orca's way, see docs/agent-compat.md): the questions
//! come from the asking tool's `PreToolUse` hook, and the user's answers, sent all at once, are pressed in its
//! terminal a step at a time, as its own selector takes them (the plugin's `[ask]`).
//!
//! A form the declared keys can't answer (a multi-select without `toggle`, Claude Code's options with previews,
//! which take other keys) is not offered: the user answers it from the screen.

use duolo_core::{FormAnswer, Question, QuestionOption};
use serde_json::Value;

use crate::manifest::AskSpec;

/// One step pressed in its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Keys, as they are.
    Keys(String),
    /// The user's words, pasted.
    Text(String),
}

/// The questions in a tool's input: `{"questions": [{"question", "header", "options": [{"label", "description"}],
/// "multiSelect"}]}` (Claude Code's AskUserQuestion; Codex's request_user_input has the same, without
/// `multiSelect`). None when there are none, or `spec` can't answer them.
pub(crate) fn questions(spec: &AskSpec, input: &Value) -> Option<Vec<Question>> {
    let raw = input["questions"].as_array().filter(|q| !q.is_empty())?;
    let mut questions = Vec::new();
    for q in raw {
        let options = q["options"].as_array().map(Vec::as_slice).unwrap_or_default();
        // Previews make another selector, with keys of its own.
        if options.iter().any(|o| o["preview"].as_str().is_some_and(|p| !p.trim().is_empty())) {
            return None;
        }
        let options: Vec<QuestionOption> = options
            .iter()
            // Dropping a malformed option would shift all following key numbers.
            .map(|o| {
                let label = o["label"].as_str().or_else(|| o.as_str()).filter(|s| !s.trim().is_empty())?.to_string();
                let description = o["description"].as_str().filter(|d| *d != label).unwrap_or_default().to_string();
                Some(QuestionOption { label, description })
            })
            .collect::<Option<_>>()?;
        let multi = ["multiSelect", "multi", "multiple"].iter().any(|k| q[k].as_bool() == Some(true));
        let question = Question {
            header: q["header"].as_str().unwrap_or_default().to_string(),
            question: q["question"].as_str().unwrap_or_default().to_string(),
            other: q["custom"] != false && !(if multi { &spec.multi_words } else { &spec.words }).is_empty(),
            options,
            multi,
            text_input: None,
            secret: q["isSecret"].as_bool() == Some(true),
        };
        let answerable =
            (!question.options.is_empty() || question.other) && (!question.multi || !spec.toggle.is_empty());
        if question.question.is_empty() || !answerable {
            return None;
        }
        questions.push(question);
    }
    Some(questions)
}

/// The steps that answer `questions` with `answers` (each fits its question), or None when they don't.
pub fn steps(spec: &AskSpec, questions: &[Question], answers: &[FormAnswer]) -> Option<Vec<Step>> {
    if answers.len() != questions.len() || !answers.iter().zip(questions).all(|(a, q)| a.fits(q)) {
        return None;
    }
    let mut steps = Vec::new();
    for (q, a) in questions.iter().zip(answers) {
        let words = a.text.trim();
        let mut press = |template: &[String], n: usize| {
            for step in template {
                expand(step, q, n, words, &mut steps);
            }
        };
        if q.multi {
            for &i in &a.picked {
                press(&spec.toggle, i + 1);
            }
            if !words.is_empty() {
                press(&spec.multi_words, 0);
            }
            press(&spec.multi_done, 0);
        } else if words.is_empty() {
            press(&spec.pick, a.picked.first()? + 1);
        } else {
            press(&spec.words, 0);
        }
    }
    let one_choice = questions.len() == 1 && !questions[0].multi;
    if !one_choice {
        for step in &spec.submit {
            expand(step, &questions[0], 0, "", &mut steps);
        }
    }
    Some(steps)
}

fn expand(template: &str, q: &Question, n: usize, words: &str, steps: &mut Vec<Step>) {
    match template {
        "{n}" => steps.push(Step::Keys(n.to_string())),
        "{other}" => steps.push(Step::Keys((q.options.len() + 1).to_string())),
        "{text}" => steps.push(Step::Text(words.to_string())),
        _ => match template.strip_prefix("{rows:").and_then(|t| t.strip_suffix('}')) {
            Some(keys) => steps.extend(std::iter::repeat_n(Step::Keys(keys.to_string()), q.options.len())),
            None => steps.push(Step::Keys(template.to_string())),
        },
    }
}

/// The form takes keys: its screen shows what the plugin says it does then.
pub(crate) fn ready(spec: &AskSpec, screen: &str) -> bool {
    let screen = screen.to_lowercase();
    spec.ready.iter().any(|r| screen.contains(&r.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude() -> AskSpec {
        AskSpec {
            tools: vec!["AskUserQuestion".into()],
            ready: vec!["enter to select".into(), "space to toggle".into()],
            step_ms: 1000,
            pick: vec!["{n}".into()],
            words: vec!["{other}".into(), "{text}".into(), "\r".into()],
            toggle: vec!["{n}".into()],
            multi_words: vec!["{other}".into(), "{text}".into(), "\r".into()],
            multi_done: vec!["\u{1b}[C".into()],
            submit: vec!["\r".into()],
        }
    }

    fn codex() -> AskSpec {
        AskSpec {
            tools: vec!["request_user_input".into()],
            ready: vec!["enter to submit".into()],
            step_ms: 1000,
            pick: vec!["{n}".into()],
            words: vec!["{rows:\u{1b}[B}".into(), "\t".into(), "{text}".into(), "\r".into()],
            ..AskSpec::default()
        }
    }

    fn keys(k: &str) -> Step {
        Step::Keys(k.into())
    }

    /// What Claude Code 2.1.345 asked in its terminal, and the keys that answered it there (Medium; Red, Blue).
    #[test]
    fn claude_code_is_answered_as_it_was_live() {
        let input = json!({"questions": [
            {"question": "Pick a size", "header": "Size", "multiSelect": false, "options": [
                {"label": "Small", "description": "Small size"}, {"label": "Medium", "description": "Medium"}, {"label": "Large", "description": "Large size"}]},
            {"question": "Pick colors", "header": "Colors", "multiSelect": true, "options": [
                {"label": "Red", "description": "Red color"}, {"label": "Green", "description": "Green color"}, {"label": "Blue", "description": "Blue color"}]},
        ]});
        let qs = questions(&claude(), &input).unwrap();
        assert_eq!((qs[0].header.as_str(), qs[0].multi, qs[0].other, qs[1].multi), ("Size", false, true, true));
        assert_eq!(qs[0].options[1].description, "", "a description only repeating the label");
        let answers = [
            FormAnswer { picked: vec![1], text: String::new() },
            FormAnswer { picked: vec![0, 2], text: String::new() },
        ];
        let steps = steps(&claude(), &qs, &answers).unwrap();
        assert_eq!(steps, [keys("2"), keys("1"), keys("3"), keys("\u{1b}[C"), keys("\r")]);
    }

    /// What Qwen Code 0.30.6 asked (its PreToolUse hook's input), and the keys that answered it in its terminal
    /// (own words "Huge"; Red, Blue and own words "Pink"), as its declaration presses them.
    #[test]
    fn qwen_code_is_answered_as_it_was_live() {
        let manifest = crate::manifest::Manifest::parse(include_str!("../agents/qwen/agent.toml")).unwrap();
        let qwen = manifest.ask.unwrap();
        let input = json!({"questions": [
            {"question": "Pick a size", "header": "Size", "multiSelect": false, "options": [
                {"label": "Small", "description": "Small size"}, {"label": "Medium", "description": "Medium size"}, {"label": "Large", "description": "Large size"}]},
            {"question": "Pick colors", "header": "Colors", "multiSelect": true, "options": [
                {"label": "Red", "description": "Red color"}, {"label": "Green", "description": "Green color"}, {"label": "Blue", "description": "Blue color"}]},
        ]});
        let qs = questions(&qwen, &input).unwrap();
        assert!(qs[0].other && qs[1].other && qs[1].multi);
        let answers = [
            FormAnswer { picked: vec![], text: "Huge".into() },
            FormAnswer { picked: vec![0, 2], text: "Pink".into() },
        ];
        let pressed = steps(&qwen, &qs, &answers).unwrap();
        let expected = [
            keys("4"),
            Step::Text("Huge".into()),
            keys("\r"),
            keys("1"),
            keys(" "),
            keys("3"),
            keys(" "),
            keys("4"),
            Step::Text("Pink".into()),
            keys("\u{1b}[A"),
            keys("\u{1b}[C"),
            keys("\r"),
        ];
        assert_eq!(pressed, expected);
        let lone = json!({"questions": [input["questions"][0].clone()]});
        let lone = questions(&qwen, &lone).unwrap();
        let medium = [FormAnswer { picked: vec![1], text: String::new() }];
        assert_eq!(steps(&qwen, &lone, &medium).unwrap(), [keys("2")], "a number sends a lone choice");
        assert!(ready(&qwen, "↑/↓: Navigate | ←/→: Switch tabs | Enter: Select | Esc: Cancel"));
        assert!(ready(&qwen, "↑/↓: Navigate | ←/→: Switch tabs | Space: Toggle | Enter: Confirm | Esc: Cancel"));
    }

    #[test]
    fn own_words_and_a_lone_choice() {
        let input = json!({"questions": [{"question": "Which?", "options": [{"label": "A"}, {"label": "B"}]}]});
        let qs = questions(&claude(), &input).unwrap();
        let words = [FormAnswer { picked: vec![], text: " C ".into() }];
        let pressed = steps(&claude(), &qs, &words).unwrap();
        assert_eq!(pressed, [keys("3"), Step::Text("C".into()), keys("\r")], "no submit after a lone choice");
        assert_eq!(steps(&claude(), &qs, &[FormAnswer { picked: vec![1], text: String::new() }]).unwrap(), [keys("2")]);
        assert!(steps(&claude(), &qs, &[FormAnswer::default()]).is_none(), "doesn't fit");
        let codex_qs = questions(&codex(), &input).unwrap();
        let codex_steps = steps(&codex(), &codex_qs, &words).unwrap();
        assert_eq!(codex_steps, [keys("\u{1b}[B"), keys("\u{1b}[B"), keys("\t"), Step::Text("C".into()), keys("\r")]);
    }

    #[test]
    fn forms_the_keys_cannot_answer_are_left_to_the_screen() {
        let multi = json!({"questions": [{"question": "Which?", "multiSelect": true, "options": [{"label": "A"}]}]});
        assert!(questions(&codex(), &multi).is_none(), "no toggle");
        let previews = json!({"questions": [{"question": "Which?", "options": [{"label": "A", "preview": "fn a()"}]}]});
        assert!(questions(&claude(), &previews).is_none());
        assert!(questions(&claude(), &json!({"questions": []})).is_none());
        assert!(questions(&claude(), &json!({})).is_none());
        let malformed = json!({"questions":[{"question":"Which?", "options":[{}, {"label":"B"}]}]});
        assert!(questions(&claude(), &malformed).is_none());
        let fixed = json!({"questions":[{"question":"Which?", "custom":false, "options":["A","B"]}]});
        assert!(!questions(&claude(), &fixed).unwrap()[0].other);
        let bare = json!({"questions": [{"question": "Key?", "isSecret": true}]});
        let qs = questions(&codex(), &bare).unwrap();
        assert!(qs[0].secret && qs[0].options.is_empty());
        assert!(ready(&claude(), "  ↑/↓ to navigate · Enter to select"));
        assert!(!ready(&claude(), "You can answer in a moment"));
    }
}
