import { describe, expect, it } from "vitest";

import behavior from "../../../mobile/contract/behavior.json";
import { answerFits, toggled, written } from "./AskForm";
import type { FormAnswer, Question } from "../lib/api";

/** As the contract writes an answer: no empty fields. */
const plain = (a: FormAnswer): FormAnswer => ({
  ...((a.picked ?? []).length > 0 ? { picked: a.picked } : {}),
  ...((a.text ?? "") !== "" ? { text: a.text } : {}),
});

describe("AskForm, as the phones (mobile/contract/behavior.json forms)", () => {
  it("fits only what the question takes", () => {
    for (const c of behavior.forms.fits) {
      expect(answerFits(c.question as Question, c.answer as FormAnswer), c.name).toBe(c.out);
    }
  });

  it("ticks and picks", () => {
    for (const c of behavior.forms.toggle) {
      expect(plain(toggled(c.question as Question, c.answer as FormAnswer, c.option)), c.name).toEqual(c.out);
    }
  });

  it("own words go with the ticks, or stand instead of the pick", () => {
    for (const c of behavior.forms.write) {
      expect(plain(written(c.question as Question, c.answer as FormAnswer, c.text)), c.name).toEqual(c.out);
    }
  });
});
