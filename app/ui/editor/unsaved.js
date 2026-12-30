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

/** Whether the template can be closed. `text` tells why it is asked. */
export async function leaveTemplate(session, text) {
  await session.flush();
  if (!session.dirty()) return true;
  const answer = await ask({
    title: t("unsaved.title", { name: session.state().name }),
    text,
    buttons: [
      { id: "save", text: t("save"), primary: true },
      { id: "discard", text: t("discard") },
      { id: "stay", text: t("cancel") },
    ],
  });
  if (answer === "discard") return true;
  if (answer !== "save") return false;
  try {
    return await saveTemplate(session);
  } catch (error) {
    await notify(t("saveFailed", { error: String(error) }));
    return false;
  }
}
