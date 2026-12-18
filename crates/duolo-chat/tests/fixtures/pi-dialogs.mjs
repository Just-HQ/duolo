// Local-only Pi command for exercising RPC without a model or credentials.
import { writeFileSync } from "node:fs";
export default function (pi) {
  pi.registerCommand("duolotest", {
    description: "Exercise extension dialogs",
    handler: async (_, ctx) => {
      const confirm = await ctx.ui.confirm("Proceed?", "A local test.");
      const color = await ctx.ui.select("Color?", ["Red", "Blue"]);
      const name = await ctx.ui.input("Name?", "Type here");
      const edit = await ctx.ui.editor("Edit", "  one\n  two");
      const concurrent = await Promise.all([ctx.ui.input("First?"), ctx.ui.input("Second?")]);
      writeFileSync("answers.json", JSON.stringify([confirm, color, name, edit, ...concurrent]));
      ctx.ui.notify("Done");
    },
  });
  pi.registerCommand("duolocancel", {
    description: "Cancel a pending extension dialog",
    handler: async (_, ctx) => {
      const value = await ctx.ui.input("Cancel?");
      writeFileSync("cancelled.json", JSON.stringify(value === undefined));
    },
  });
  pi.registerCommand("duolotimeout", {
    description: "Time out an extension dialog",
    handler: async (_, ctx) => {
      const value = await ctx.ui.select("Expire?", ["One"], { timeout: 400 });
      writeFileSync("expired.json", JSON.stringify(value === undefined));
    },
  });
}
