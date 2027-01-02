(function (global) {
  "use strict";

  // PD-UNSAVED-CLOSE-01: before something ends that holds unsaved changes, ask once
  // 儲存／不儲存／取消 (REQ-07). Every window answers for its own changes; the one that is
  // asked to end the program, or to switch the project, also asks the others. The windows
  // talk through the event API, so this needs no command and no permission of its own.
  //
  // A source is what can be unsaved in this window:
  //   { id, label, isDirty(), save(), discard(how), keep() }
  // save() rejects with the reason. discard("memory") puts back what was saved last,
  // discard("exit") only sees to it that nothing of it comes back after the program has
  // ended, and keep() takes that back when the program did not end after all.

  const EVENT = "eluslot-unsaved";
  const LOCK = "eluslot-unsaved-question";
  const LIST_MS = 3000;
  const SAVE_MS = 60000;
  const MAIN = "main";
  const WINDOWS = { main: "主視窗", "ui-editor": "UI 編輯視窗", "ui-viewer": "UI 預覽視窗" };
  const SCOPES = { switch: ["scene", "design", "preferences"] };

  const sources = [];
  const waiting = new Map(); // answers of other windows, by id
  let number = 0;
  let dialog = null; // the open question
  let asking = 0; // how many questions of choose() are open
  // The one decision about closing: { number, over, end }. `number` is the newest close that the
  // host gave it, `over` says that its answer is given, and `end` comes after that.
  let deciding = null;
  let telling = Promise.resolve();

  const register = (source) => {
    const at = sources.findIndex((known) => known.id === source.id);
    if (at < 0) sources.push(source);
    else sources[at] = source;
  };
  const reasonOf = (err) => String((err && err.message) || err || "沒有說明原因");
  const tell = (text) => {
    if (global.UnsavedChanges.notify) global.UnsavedChanges.notify(text);
  };
  const appWindow = () => global.__TAURI__?.window?.getCurrentWindow?.() || null;
  const ownLabel = () => appWindow()?.label || MAIN;
  const nameOf = (label) => WINDOWS[label] || label;

  // The host closes the window (`window_close.rs`): only it also gets past the listeners of a page
  // that was loaded before this one, and it asks by itself when this page does not answer. It
  // gives the number of the close, or null when what is said does not count (any more).
  const invokeHost = (state, number) =>
    global.__TAURI__.core.invoke("window_close_told", { args: { state, number } });
  function tellHost(state, number = null) {
    const answer = telling.then(() => invokeHost(state, number));
    telling = answer.catch(() => null);
    return answer;
  }

  // The browser is about to stop the page for a question or a message of its own. That has to be
  // on its way before; the timer runs when the page does again.
  function browserAsks() {
    if (!appWindow()) return;
    telling = invokeHost("blocked", null).catch(() => null);
    setTimeout(() => tellHost("unblocked").catch(() => {}), 0);
  }

  async function otherWindows() {
    const all = global.__TAURI__?.window?.getAllWindows;
    if (!all) return [];
    return (await all()).map((w) => w.label).filter((label) => label !== ownLabel());
  }

  function inTime(promise, ms) {
    let timer;
    const late = new Promise((_, reject) => {
      // The time that somebody takes to answer does not count.
      const wait = () => { timer = setTimeout(() => (asking ? wait() : reject(new Error("沒有回應"))), ms); };
      wait();
    });
    return Promise.race([promise, late]).finally(() => clearTimeout(timer));
  }

  // ── This window ──────────────────────────────────────────────────────────

  // A field that is still being typed in reports its value only when it loses the focus.
  function finishTyping() {
    const el = global.document?.activeElement;
    if (!el || !el.blur || !/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.closest?.("dialog")) return;
    el.blur();
    el.focus();
  }

  function ownDirty(ids) {
    finishTyping();
    return sources
      .filter((s) => (!ids || ids.includes(s.id)) && s.isDirty())
      .map((s) => ({ id: s.id, label: s.label }));
  }

  async function saveOwn(ids) {
    const failed = [];
    for (const s of sources.filter((one) => ids.includes(one.id))) {
      try {
        await inTime(Promise.resolve(s.save()), SAVE_MS);
        if (s.isDirty()) throw new Error("仍有未存檔的內容");
      } catch (err) {
        failed.push(s.label + "：" + reasonOf(err));
      }
    }
    return failed;
  }

  // ── The other windows ────────────────────────────────────────────────────

  async function request(to, op, data, ms) {
    const id = ownLabel() + "-" + Date.now() + "-" + (number += 1);
    const answer = new Promise((resolve) => waiting.set(id, resolve));
    try {
      await global.__TAURI__.event.emit(EVENT, { id, to, from: ownLabel(), op, ...data });
      return await inTime(answer, ms);
    } finally {
      waiting.delete(id);
    }
  }

  async function onMessage(event) {
    const m = event.payload || {};
    if (m.to !== ownLabel()) return;
    if (m.op === "answer") {
      waiting.get(m.id)?.(m.data);
      return;
    }
    let data = null;
    if (m.op === "list") data = ownDirty(m.ids);
    if (m.op === "save") data = await saveOwn(m.ids || []);
    if (m.op === "discard") data = discardOwn(m.ids || [], m.how);
    await global.__TAURI__.event.emit(EVENT, { id: m.id, to: m.from, from: ownLabel(), op: "answer", data });
  }

  function discardOwn(ids, how) {
    for (const s of sources) if (ids.includes(s.id) && s.discard) s.discard(how);
    return true;
  }

  // What is unsaved, by window: [{ window, own, silent, items: [{ id, label }] }]
  async function collect(action, only) {
    const found = [{ window: ownLabel(), own: true, items: ownDirty(only || SCOPES[action]) }];
    if (action === "quit" || action === "switch") {
      const answers = await Promise.all((await otherWindows()).map(async (label) => {
        try {
          return { window: label, items: await request(label, "list", { ids: SCOPES[action] }, LIST_MS) };
        } catch (_err) {
          // It may have been closed just now; otherwise nobody knows what is in it.
          if (!(await otherWindows()).includes(label)) return { window: label, items: [] };
          return { window: label, silent: true, items: [{ id: "", label: "沒有回應，無法確認是否已存檔" }] };
        }
      }));
      found.push(...answers);
    }
    return found.filter((w) => w.items.length);
  }

  async function save(found) {
    const failed = [];
    for (const w of found) {
      const ids = w.items.map((i) => i.id);
      let problems;
      if (w.own) problems = await saveOwn(ids);
      else if (w.silent) problems = ["視窗沒有回應"];
      else {
        try {
          problems = await request(w.window, "save", { ids }, SAVE_MS + LIST_MS);
        } catch (err) {
          problems = [reasonOf(err)];
        }
      }
      failed.push(...problems.map((p) => (w.own ? p : nameOf(w.window) + "，" + p)));
    }
    return failed;
  }

  // ── The question ─────────────────────────────────────────────────────────

  const SAVE_QUESTION = {
    id: "unsaved-ask",
    title: "要儲存變更嗎？",
    text: "不儲存的話，上次存檔後的修改會消失。",
    buttons: [
      { id: "cancel", label: "取消" },
      { id: "discard", label: "不儲存" },
      { id: "save", label: "儲存" },
    ],
  };

  // The last button is the main one; "cancel" is also what Esc means.
  function openQuestion(spec) {
    const main = spec.buttons[spec.buttons.length - 1].id;
    const first = spec.focus || main;
    const el = global.document.createElement("dialog");
    el.id = spec.id;
    el.setAttribute("aria-label", spec.title);
    el.className = "arch-import-preview-dialog";
    el.innerHTML =
      "<h2>" + spec.title + "</h2>" +
      "<p>" + spec.text + "</p>" +
      '<ul data-unsaved="items"></ul>' +
      '<p role="alert" data-unsaved="error"></p>' +
      '<menu class="unsaved-actions">' +
      spec.buttons.map((b) =>
        '<button type="button" class="tool-btn' + (b.id === main ? " primary" : "") + '" data-unsaved="' + b.id + '"' +
        (b.id === first ? " autofocus" : "") + ">" + b.label + "</button>").join("") +
      "</menu>";
    global.document.body.appendChild(el);
    const q = (name) => el.querySelector('[data-unsaved="' + name + '"]');
    const BUTTONS = spec.buttons.map((b) => b.id);
    let answer = null;
    let gone = false;
    const give = (value) => {
      if (!answer) return;
      const done = answer;
      answer = null;
      for (const name of BUTTONS) q(name).disabled = true;
      done(value);
    };
    for (const name of BUTTONS) q(name).onclick = () => give(name);
    // The browser may close more than the topmost dialog on Esc: take the key before it does.
    el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.isComposing) return;
      e.preventDefault();
      if (!e.repeat) give("cancel");
    });
    el.addEventListener("cancel", (e) => {
      e.preventDefault();
      give("cancel");
    });
    el.addEventListener("close", () => {
      if (gone || el.open) return;
      if (answer) give("cancel");
      else el.showModal(); // saving goes on
    });
    el.showModal();
    return {
      ask(found, problems) {
        const list = q("items");
        list.textContent = "";
        for (const w of found) {
          for (const item of w.items) {
            const li = global.document.createElement("li");
            li.textContent = (w.own ? "" : nameOf(w.window) + "：") + item.label;
            list.appendChild(li);
          }
        }
        q("error").textContent = problems.length ? "還沒有存好，內容都保留著。\n" + problems.join("\n") : "";
        for (const name of BUTTONS) q(name).disabled = false;
        q(first).focus();
        return new Promise((resolve) => { answer = resolve; });
      },
      busy: () => { q("error").textContent = "正在儲存…"; },
      focus: () => q(first).focus(),
      close() {
        gone = true;
        el.close();
        el.remove();
      },
    };
  }

  /**
   * Another question, also while the one about saving is open: { title, text, items, buttons,
   * focus }. Gives the id of the button; "cancel" also for Esc. The texts are fixed ones of the
   * program; what comes from outside belongs into `items`.
   */
  async function choose(spec) {
    const below = dialog;
    const mine = openQuestion({ ...spec, id: "unsaved-choice" });
    dialog = mine;
    asking += 1;
    try {
      const items = (spec.items || []).map((label) => ({ label }));
      return await mine.ask([{ own: true, items }], []);
    } finally {
      asking -= 1;
      mine.close();
      dialog = below;
    }
  }

  function withLock(work) {
    const locks = global.navigator?.locks;
    if (!locks) return work(true);
    return locks.request(LOCK, { ifAvailable: true }, (lock) => work(!!lock));
  }

  const NOTHING = { answer: "clean", async commit() {}, undo() {} };
  const STAY = { answer: "stay", async commit() {}, undo() {} };

  /**
   * `action`: "quit" (all windows), "switch" (what belongs to the project, all windows),
   * "window" (this window) or "document" (the sources in `only`).
   * `answer` is "clean" (nothing to ask about), "saved", "discard" or "stay". Nothing is
   * thrown away before commit(how), which the caller does once it really goes on.
   */
  async function confirm(action, only) {
    if (dialog) {
      dialog.focus();
      return STAY;
    }
    return withLock(async (free) => {
      if (!free) {
        tell("另一個視窗正在詢問是否存檔，請先在那裡回答。");
        return STAY;
      }
      let found = await collect(action, only);
      if (!found.length) return NOTHING;
      if (!(await onScreen())) return STAY;
      const result = await question().finally(() => {
        dialog.close();
        dialog = null;
      });
      return (await offScreen()) ? result : STAY;

      async function question() {
        dialog = openQuestion(SAVE_QUESTION);
        for (let problems = []; ;) {
          const answer = await dialog.ask(found, problems);
          if (answer === "cancel") return STAY;
          if (answer === "discard") return discardLater(found);
          dialog.busy();
          problems = await save(found);
          found = await collect(action, only);
          if (!found.length) return { ...NOTHING, answer: "saved" };
          if (!problems.length) problems = ["仍有未存檔的內容。"];
        }
      }
    });
  }

  function discardLater(found) {
    const own = found.filter((w) => w.own).flatMap((w) => w.items.map((i) => i.id));
    return {
      answer: "discard",
      found,
      async commit(how) {
        discardOwn(own, how);
        await Promise.all(found.filter((w) => !w.own && !w.silent).map((w) =>
          request(w.window, "discard", { ids: w.items.map((i) => i.id), how }, LIST_MS).catch(() => {})));
      },
      undo() {
        for (const s of sources) if (own.includes(s.id) && s.keep) s.keep();
      },
    };
  }

  // ── Closing this window ──────────────────────────────────────────────────

  const closeAction = () => (ownLabel() === MAIN ? "quit" : "window");

  /**
   * Tells the host something about the newest close. Gives null if that close is over, and
   * undefined if there is none (結束 of the menu).
   */
  async function tellNewest(state) {
    for (;;) {
      const number = deciding ? deciding.number : null;
      if (number === null) return undefined;
      const answer = await tellHost(state, number);
      if (answer !== null || !deciding || deciding.number === number) return answer;
    }
  }

  // A question of this page takes as long as it takes. Both give false if the close is over.
  async function onScreen() {
    for (;;) {
      const asked = Date.now();
      if ((await tellNewest("busy")) === null) return false;
      // If the page hung meanwhile, the answer is an old one.
      if (Date.now() - asked < 1000) return true;
    }
  }
  async function offScreen() {
    const counts = (await tellNewest("free").catch(() => null)) !== null;
    if (!counts) tell("已選擇保留視窗，沒有關閉。");
    return counts;
  }

  /** Runs `work` as the decision, or comes back to the one that is running. */
  async function alone(work, number = null) {
    if (deciding) {
      focusQuestion();
      return;
    }
    let ended;
    const mine = { number, over: false, end: new Promise((resolve) => { ended = resolve; }) };
    deciding = mine;
    let goes = false;
    try {
      goes = (await work()) === true;
    } finally {
      // 結束 that came to nothing: the closes that it took over stay as well.
      if (!mine.over) {
        mine.over = true;
        if (!goes) await tellNewest("stay").catch(() => {});
      }
      if (!goes) global.ProjectWizardUI?.goOn?.();
      deciding = null;
      ended();
    }
  }

  function focusQuestion() {
    if (dialog) dialog.focus();
    else global.ProjectWizardUI?.focus?.();
  }

  async function askWizard() {
    const wizard = global.ProjectWizardUI;
    if (!wizard?.isOpen?.()) return "nothing";
    if (!(await onScreen())) return "stay";
    const answer = await wizard.confirmQuit();
    return (await offScreen()) ? answer : "stay";
  }

  /**
   * Everything that is asked before the window closes (`action` "window") or the program ends
   * ("quit"), in this order: unsaved work, the wizard. Nobody else decides about it, and there
   * is no answer before all of it is answered: null to stay, or what confirm() gives, and
   * `asked`, whether there was any question.
   */
  async function askAll(action) {
    const wizard = global.ProjectWizardUI;
    // While it creates the project it stays, and a question that it has open comes first.
    if (wizard?.stays?.()) return null;
    if (wizard?.isAsking?.() && (await askWizard()) === "stay") return null;
    for (;;) {
      const result = await confirm(action);
      if (result.answer === "stay") return null;
      const answer = await askWizard();
      if (answer === "stay") return null;
      const asked = result.answer !== "clean" || answer === "discard";
      // Meanwhile another window may have got something that nobody was asked about.
      if (answer !== "discard" || (await isCovered(action, result))) return { ...result, asked };
    }
  }

  async function isCovered(action, result) {
    const key = (w, item) => w.window + "\n" + item.id;
    const known = new Set((result.found || []).flatMap((w) => w.items.map((item) => key(w, item))));
    return (await collect(action)).every((w) => w.items.every((item) => known.has(key(w, item))));
  }

  async function closeFailed(err) {
    tell("視窗沒有關閉：" + reasonOf(err));
    deciding.over = true;
    await tellNewest("failed").catch(() => {});
    return false;
  }

  // The main window ends the program, also when other windows are open.
  async function end(result) {
    try {
      await result.commit("exit");
      const counts = (await tellNewest("go")) !== null;
      deciding.over = true;
      if (!counts) {
        result.undo();
        return false;
      }
      if (ownLabel() === MAIN && (await otherWindows()).length) {
        await global.__TAURI__.core.invoke("host_request_shutdown");
        return true;
      }
      // The host lets it go now: that needs no more than the permission to close.
      await appWindow().close();
      return true;
    } catch (err) {
      result.undo();
      throw err;
    }
  }

  async function decide() {
    try {
      const result = await askAll(closeAction());
      if (result) return await end(result);
      deciding.over = true;
      await tellNewest("stay").catch(() => {});
      return false;
    } catch (err) {
      return closeFailed(err);
    }
  }

  async function onWindowClose(event) {
    event.preventDefault();
    await wanted("heard");
  }

  /** Somebody wants to close the window. While there is a decision, it only gets the number. */
  async function wanted(state) {
    for (;;) {
      const number = await tellHost(state).catch(() => null);
      // Over already, or the host asks: then it comes again if it is still wanted.
      if (number === null) return;
      if (!deciding) return alone(decide, number);
      if (!deciding.over) {
        deciding.number = number;
        focusQuestion();
        await tellHost("busy", number).catch(() => {});
        return;
      }
      // Its answer was about the close before this one.
      await deciding.end;
      state = "heard";
    }
  }

  // F5, or anything else that loads the page again: the browser asks before that is lost.
  function onLeave(event) {
    let open;
    try {
      open = ownDirty().length > 0 || !!global.ProjectWizardUI?.isOpen?.();
    } catch (_err) {
      open = true; // nobody knows
    }
    if (!open) return;
    event.preventDefault();
    browserAsks();
  }

  async function start() {
    global.addEventListener?.("beforeunload", onLeave);
    if (!appWindow()) return;
    for (const name of ["alert", "confirm", "prompt"]) {
      const own = global[name];
      if (own) global[name] = (...args) => { browserAsks(); return own.apply(global, args); };
    }
    await global.__TAURI__.event.listen(EVENT, onMessage);
    await appWindow().onCloseRequested(onWindowClose);
    // The window may have been closed while the page was loading.
    void wanted("ready");
  }

  const api = { register, confirm, choose, alone, askAll, start, notify: null };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  global.UnsavedChanges = api;
})(typeof window !== "undefined" ? window : globalThis);
