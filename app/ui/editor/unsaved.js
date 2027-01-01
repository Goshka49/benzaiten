// What is asked before a change is lost, or replaces the one of another program.

import { t } from "../i18n.js";
import { ask } from "./dialog.js";

/** A failure that has no other place. */
export const notify = (text) =>
  ask({ title: t("problem"), text, buttons: [{ id: "ok", text: t("ok"), primary: true }] });

/** Whether the template is saved. A failure rejects. */
export async function saveTemplate(session) {
  const conflicts = await session.save(false);
  if (!conflicts.length) return true;
  const answer = await ask({
    title: t("conflict.title"),
    text: t("conflict.text"),
    list: conflicts,
    buttons: [
      { id: "stay", text: t("cancel") },
      { id: "force", text: t("conflict.force") },
    ],
  });
  if (answer !== "force") return false;
  await session.save(true);
  return true;
}

/** Whether the values that were not accepted can be lost. There is nothing to save. */
async function leaveRefused(session) {
  const n = session.refusals();
  if (!n) return true;
  const answer = await ask({
    title: t("refused.title", { name: session.state().name }),
    text: t("refused.text", { n }),
    buttons: [
      { id: "stay", text: t("refused.back"), primary: true },
      { id: "discard", text: t("refused.close") },
    ],
  });
  return answer === "discard";
}

/** Whether the template can be closed. `text` tells why it is asked. */
export async function leaveTemplate(session, text) {
  await session.flush();
  if (!session.dirty()) return leaveRefused(session);
  const n = session.refusals();
  const answer = await ask({
    title: t("unsaved.title", { name: session.state().name }),
    text: n ? `${text} ${t("refused.text", { n })}` : text,
    buttons: [
      { id: "save", text: t("save"), primary: true },
      { id: "discard", text: t("discard") },
      { id: "stay", text: t("cancel") },
    ],
  });
  if (answer === "discard") return true;
  if (answer !== "save") return false;
  try {
    // "Save" does not save these values: it is not a reason to lose them.
    return (await saveTemplate(session)) && (await leaveRefused(session));
  } catch (error) {
    await notify(t("saveFailed", { error: String(error) }));
    return false;
  }
}
