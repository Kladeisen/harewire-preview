// The panel with the changed files, request by request, and taking them back. What the program says no to is shown in
// its own words.

const CHANGES = (app) => {
  const el = h("div");
  let shownFor = null; // the session these are of
  let requests = null; // null: not there yet
  let trouble = "";
  let sure = null; // the row and the kind of undo that was pressed once
  let said = ""; // what the program said to the last try
  let refused = false;
  let conflict = null;
  let override = null;
  let busy = false;
  let loading = null;

  const busyHead = (head) => head.state === "working" || head.state === "waiting";

  async function load() {
    const session = app.open;
    if (!session) return;
    const mine = (loading = Symbol("changes"));
    sure = null;
    if (shownFor !== session) {
      conflict = null;
      [shownFor, requests, trouble, sure, said, refused] = [session, null, "", null, "", false];
      draw();
    }
    try {
      const answer = await app.link.get(`/api/changes?id=${encodeURIComponent(session.id)}`);
      if (app.open !== session || mine !== loading) return;
      [requests, trouble] = [answer.requests ?? [], ""];
    } catch (e) {
      if (app.open !== session || mine !== loading) return;
      requests = null;
      trouble = e.message;
    }
    loading = null;
    draw();
  }

  async function undo(row, kind) {
    const session = shownFor;
    if (sure?.row !== row || sure.kind !== kind || !row.can || !requests?.includes(row)) return;
    if (busy || loading || app.open !== session || busyHead(session.head) || app.status !== "open")
      return;
    const { request } = row;
    conflict = null;
    override = null;
    busy = true;
    draw();
    try {
      const answer = await app.link.post("/api/undo", { session: session.id, request, unsure: kind === "unsure" });
      if (shownFor === session) [said, refused] = [answer.text || "Taken back.", false];
      app.announce("Taken back.");
    } catch (e) {
      if (shownFor === session) {
        [said, refused] = [e.message, e.status > 0];
        if (e.status === 409) conflict = request;
        if (e.status === 409 && e.message.endsWith("To go back only to that version, say `--unsure`"))
          override = request;
      }
      app.announce(e.message);
    }
    busy = false;
    if (shownFor !== session || app.open !== session) return draw();
    sure = null;
    await load();
    el.querySelector(".said")?.focus();
  }

  const names = (files) => (files.length === 1 ? oneLine(files[0].path) : many(files.length, "file"));

  /** One more click to be sure, because this cannot be undone again. */
  function button(row, kind, label, files, extra = "") {
    if (row.request == null) return h("p", { class: "fine" }, "The request number is missing. Cannot take it back.");
    const act = () => {
      if (loading || !requests?.includes(row)) return;
      sure = { row, kind };
      draw();
      el.querySelector(".sure .main")?.focus();
    };
    if (sure?.row !== row || sure.kind !== kind)
      return h(
        "div",
        { class: "sure" },
        h(
          "button",
          { class: "push", type: "button", "data-undo": kind, disabled: busy, onclick: act },
          icon("back"),
          label,
        ),
      );
    const no = () => {
      sure = null;
      draw();
      el.querySelector(`[data-undo=${kind}]`)?.focus();
    };
    return h(
      "div",
      { class: "sure" },
      h("p", null, `${names(files)} will be as before this request. ${extra}This cannot be undone again.`),
      h(
        "button",
        { class: "push main", type: "button", disabled: busy, onclick: () => undo(row, kind) },
        "Take it back",
      ),
      h("button", { class: "push", type: "button", disabled: busy, onclick: no }, "Keep it"),
    );
  }

  function actions(request, later) {
    const files = request.files ?? [];
    const { head } = shownFor;
    if (request.undone) return null;
    if (!request.can)
      return h(
        "p",
        { class: "fine" },
        later ? "Can be taken back after the later change above." : "Cannot be taken back.",
      );
    if (!head.here)
      return h(
        "p",
        { class: "fine" },
        "Another program works on this session, so it can only be taken back there.",
      );
    if (busyHead(head)) return h("p", { class: "fine" }, "Can be taken back when the work is done.");
    if (app.status !== "open") return null;
    return files.length > 0 && button(request, "plain", `Take back ${names(files)}`, files);
  }

  function section(request, i) {
    const unsure = request.unsure ?? [];
    const files = request.files ?? [];
    const free =
      request.can &&
      !request.undone &&
      shownFor.head.here &&
      !busyHead(shownFor.head) &&
      app.status === "open";
    const later = requests.slice(0, i).some((r) => !r.undone);
    return h(
      "section",
      null,
      h("h3", null, calm(clip(request.asked || "Without words", 200))),
      request.undone &&
        h("p", null, `Taken back. ${names(files)} ${files.length === 1 ? "is" : "are"} as before.`),
      !request.undone && files.map((f) => DIFF.draw(f)),
      actions(request, later),
      free &&
        refused &&
        override === request.request &&
        !unsure.length &&
        button(
          request,
          "unsure",
          "Take it back all the same",
          files,
          "What somebody else changed in between stays as it was then. ",
        ),
      unsure.length > 0 && [
        h("h4", null, "Not certain who changed these"),
        h(
          "p",
          { class: "fine" },
          "You or another program may have had a hand in them. Look at them before you take them back.",
        ),
        unsure.map((f) => DIFF.draw(f)),
        free &&
          button(
            request,
            "unsure",
            files.length ? `Take back all, also ${names(unsure)}` : `Take back ${names(unsure)} all the same`,
            [...files, ...unsure],
          ),
      ],
    );
  }

  function draw() {
    if (!shownFor || shownFor !== app.open) return;
    const active = el.contains(document.activeElement) ? document.activeElement.dataset.undo : null;
    fill(
      el,
      said &&
        h(
          "div",
          { class: `note said${refused ? " bad-side" : ""}`, tabindex: -1, role: "status" },
          h("p", null, ticked(said)),
          conflict != null && requests?.some((r) => r.can && r.request !== conflict) &&
            h("p", null, "Taking changes back now would affect another request. Check it and choose again."),
        ),
      trouble && h("p", { class: "none" }, trouble),
      !requests && !trouble && h("p", { class: "none" }, "One moment …"),
      requests?.length === 0 && h("p", { class: "none" }, "This session has not changed any file."),
      requests?.map(section),
    );
    if (active) el.querySelector(`[data-undo=${active}]`)?.focus({ preventScroll: true });
  }

  return { el, load, draw, title: "Changed files" };
};
