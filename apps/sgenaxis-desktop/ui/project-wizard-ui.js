(function (global) {
  "use strict";

  // Six-step project wizard UI (M01-S3). Drives the host `wizard_*` command
  // bridge: wizard_begin -> wizard_apply_step (per step) -> wizard_prepare_preferences
  // -> wizard_commit, carrying the opaque token across steps; wizard_cancel on abort.
  // Same invoke/dialog idiom as project-preferences-ui.js. No JS -> FS; the host
  // owns all filesystem effects and the owner-authority snapshot.

  const invoke = (name, args) => {
    const fn = global.__TAURI__?.core?.invoke || global.__TAURI__?.invoke;
    return fn
      ? fn(name, args)
      : Promise.reject(new Error("新專案精靈需要正式 Tauri IPC；瀏覽器模式不會建立本機專案。"));
  };
  const hasInvoke = () => !!(global.__TAURI__?.core?.invoke || global.__TAURI__?.invoke);

  // Step contract derived from the WORK domain (WizardStep + ProjectDefinition
  // fields exercised by validate_definition / missing_generation_requirements).
  // `key` is the WizardStepDto kebab-case discriminant the host expects.
  const STEPS = [
    {
      key: "basics",
      title: "1／6 基本資料",
      fields: [
        { name: "name", label: "專案名稱（必填，也是新資料夾的名稱）", type: "text" },
        { name: "purpose", label: "專案目的", type: "textarea" },
      ],
    },
    {
      key: "delivery",
      title: "2／6 交付環境",
      fields: [
        { name: "deliveryForm", label: "形式（如 desktop）", type: "text" },
        { name: "deliveryPlatform", label: "平台（如 windows）", type: "text" },
        { name: "deliveryLanguage", label: "語言（如 rust）", type: "text" },
        { name: "deliveryFramework", label: "框架（如 tauri）", type: "text" },
        { name: "deliveryHasUi", label: "包含使用者介面", type: "checkbox" },
      ],
    },
    {
      key: "topology",
      title: "3／6 運作方式",
      fields: [{ name: "topology", label: "結構（如 single-crate）", type: "text" }],
    },
    {
      key: "requirements",
      title: "4／6 工具需求",
      fields: [
        { name: "requirementIntent", label: "需求意圖", type: "text" },
        { name: "requirementAcceptance", label: "驗收標準（每行一項）", type: "textarea" },
      ],
    },
    {
      key: "technology-ui",
      title: "5／6 技術與 UI UX",
      fields: [
        { name: "deliveryHost", label: "宿主（如 tauri）", type: "text" },
        { name: "deliveryHostVersion", label: "宿主版本", type: "text" },
        { name: "deliveryToolchain", label: "工具鏈（逗號分隔）", type: "text" },
      ],
    },
    { key: "preview", title: "6／6 預覽與建立", fields: [] },
  ];

  // How long the host may take to create the project before its answer counts as lost.
  const ANSWER_MS = 60000;

  // The host describes its own failures for the user; anything else never came from it.
  const hostMessage = (err) => (err && err.code && err.message ? String(err.message) : "");
  const beforeCreation = (err) =>
    hostMessage(err) ||
    "程式沒有回應這個步驟，還沒有建立專案。請再試一次；若仍失敗，請重新啟動程式。";

  // String(...) of it is the message alone, which is what the caller shows.
  function lostAnswer(err, location) {
    const detail = err && !hostMessage(err) ? "（回報問題時請附上：" + String((err && err.message) || err) + "）" : "";
    const lost = new Error(
      "專案可能已經建立在「" + (location || "選取的位置") + "」，但精靈沒有收到結果。" +
        "請先到那裡查看，不要急著再建立一次。" + detail
    );
    lost.name = "";
    return lost;
  }

  function inTime(answer) {
    let timer;
    const late = new Promise((_, reject) => {
      timer = setTimeout(() => reject(new Error("60 秒內沒有回應")), ANSWER_MS);
    });
    return Promise.race([answer, late]).finally(() => clearTimeout(timer));
  }

  const trimmed = (value) => (value === undefined || value === null ? "" : String(value).trim());

  // Build the per-step WizardDraftPatch (camelCase; host maps by step). Empty
  // text fields are omitted so a blank step is a no-op; `name` is always sent so
  // the host validator runs on the real value.
  function buildPatch(stepKey, collected) {
    const patch = {};
    const put = (key) => {
      const v = trimmed(collected[key]);
      if (v) patch[key] = v;
    };
    if (stepKey === "basics") {
      patch.name = trimmed(collected.name);
      put("purpose");
    } else if (stepKey === "delivery") {
      ["deliveryForm", "deliveryPlatform", "deliveryLanguage", "deliveryFramework"].forEach(put);
      if (collected.deliveryHasUi) patch.deliveryHasUi = true;
    } else if (stepKey === "topology") {
      put("topology");
    } else if (stepKey === "requirements") {
      if (trimmed(collected.requirementIntent)) {
        put("requirementIntent");
        put("requirementAcceptance");
      }
    } else if (stepKey === "technology-ui") {
      ["deliveryHost", "deliveryHostVersion", "deliveryToolchain"].forEach(put);
    }
    return patch;
  }

  function previewText(view) {
    if (!view) return "";
    const lines = [
      "名稱：" + (view.name || "（未命名）"),
      "目的：" + (view.purpose || "（無）"),
      "交付環境：" + (view.deliveryCount || 0) + " 個",
      "運作方式：" + (view.topology || "（未設定）"),
      "工具需求：" + (view.requirementCount || 0) + " 項",
      "建立位置：" + (view.locationPreview || "（未決定）"),
    ];
    const missing = view.missingGenerationRequirements || [];
    lines.push(
      missing.length
        ? "尚缺（供後續生成，不影響建立）：" + missing.join("、")
        : "生成所需欄位皆已齊備。"
    );
    return lines.join("\n");
  }

  // Present the modal and drive the lifecycle. Resolves to {status:"ok",path}
  // on commit, or null if the user aborts (host in-flight state is released).
  function presentWizard(firstToken, initialName) {
    let token = firstToken;
    const collected = { name: initialName || "" };
    let index = 0;
    let busy = false;
    let lastView = null;

    const dialog = document.createElement("dialog");
    dialog.id = "project-wizard-dialog";
    dialog.setAttribute("aria-label", "新專案精靈");
    dialog.className = "arch-import-preview-dialog"; // shared dialog look; the rest is in styles.css
    // No <form>: a lone text field would make the browser submit it on Enter and close the
    // dialog behind our back. Enter is handled in onEnter below.
    dialog.innerHTML =
      '<h2 data-wiz="title"></h2>' +
      '<div data-wiz="fields"></div>' +
      '<pre data-wiz="preview" class="project-wizard-preview" tabindex="-1" style="display:none"></pre>' +
      '<p role="status" aria-live="polite" data-wiz="status" class="project-wizard-status"></p>' +
      '<menu class="project-wizard-actions">' +
      '<button type="button" class="tool-btn" data-wiz="cancel">取消建立</button>' +
      '<button type="button" class="tool-btn" data-wiz="back">上一步</button>' +
      '<button type="button" class="tool-btn" data-wiz="relocate" style="display:none">另選位置</button>' +
      '<button type="button" class="tool-btn primary" data-wiz="next">下一步</button>' +
      "</menu>";
    document.body.appendChild(dialog);

    const q = (sel) => dialog.querySelector('[data-wiz="' + sel + '"]');
    const field = (name) => dialog.querySelector('[data-field="' + name + '"]');
    const setStatus = (msg) => {
      q("status").textContent = msg || "";
    };

    function readFields() {
      for (const f of STEPS[index].fields) {
        const el = field(f.name);
        if (!el) continue;
        collected[f.name] = f.type === "checkbox" ? el.checked : el.value;
      }
    }

    function controls() {
      q("back").disabled = busy || index === 0;
      q("cancel").disabled = busy;
      q("next").disabled = busy;
      q("relocate").disabled = busy;
      const last = index === STEPS.length - 1;
      q("next").textContent = last ? "建立專案" : "下一步";
      q("relocate").style.display = last ? "" : "none";
    }

    function render() {
      const step = STEPS[index];
      q("title").textContent = step.title;
      const fieldsHost = q("fields");
      fieldsHost.innerHTML = "";
      for (const f of step.fields) {
        const row = document.createElement("label");
        row.className = "project-wizard-field";
        row.textContent = f.label;
        let el;
        if (f.type === "textarea") {
          el = document.createElement("textarea");
          el.rows = 3;
        } else if (f.type === "checkbox") {
          row.className += " is-checkbox";
          el = document.createElement("input");
          el.type = "checkbox";
          el.checked = !!collected[f.name];
        } else {
          el = document.createElement("input");
          el.type = "text";
        }
        el.dataset.field = f.name;
        if (f.type !== "checkbox") el.value = collected[f.name] || "";
        row.appendChild(el);
        fieldsHost.appendChild(row);
      }
      const preview = q("preview");
      if (step.key === "preview") {
        preview.style.display = "block";
        preview.textContent = previewText(lastView);
      } else {
        preview.style.display = "none";
      }
      setStatus("");
      controls();
    }

    return new Promise((resolve) => {
      let settled = false;
      let closed = false; // the dialog went away before the wizard was settled
      let released = false;
      let lost = null; // the project may exist although we never heard so
      const finish = (value) => {
        if (settled) return;
        settled = true;
        dialog.close();
        dialog.remove();
        resolve(value);
      };

      async function release() {
        if (released) return;
        released = true;
        try {
          await invoke("wizard_cancel", { args: { token } });
        } catch (_) {
          /* best-effort release; host drops unknown tokens anyway */
        }
      }

      async function abort(reason) {
        if (busy) return;
        busy = true;
        controls();
        await release();
        if (reason) setStatus(reason);
        finish(lost ? Promise.reject(lost) : null);
      }

      async function applyCurrentStep() {
        readFields();
        const step = STEPS[index];
        const patch = buildPatch(step.key, collected);
        const res = await invoke("wizard_apply_step", {
          args: { token, step: step.key, patch },
        });
        lastView = res.view;
        return res;
      }

      async function commit() {
        // Preferences reuse the existing new-project chooser (skip/preset/import).
        const chooser = global.ProjectPreferencesUI && global.ProjectPreferencesUI.chooseNewProject;
        let choice = { presetId: null, importedJson: null };
        if (chooser) {
          const picked = await chooser();
          if (!picked) {
            setStatus("已取消偏好設定，尚未建立專案。");
            return null;
          }
          choice = picked;
        }
        if (closed) return null;
        const prepareArgs = { token };
        if (choice.importedJson) {
          prepareArgs.choice = "import";
          prepareArgs.importedJson = choice.importedJson;
        } else if (choice.presetId) {
          prepareArgs.choice = "preset";
          prepareArgs.presetId = choice.presetId;
        } else {
          prepareArgs.choice = "skip";
        }
        await invoke("wizard_prepare_preferences", { args: prepareArgs });
        if (closed) return null;
        try {
          const receipt = await inTime(invoke("wizard_commit", { args: { token } }));
          return { status: "ok", path: receipt.projectRoot };
        } catch (err) {
          if (hostMessage(err) && err.code !== "session-ended") throw err;
          // An ended wizard says nothing new: the first hint names the right place.
          if (!lost || !hostMessage(err)) lost = lostAnswer(err, lastView && lastView.locationPreview);
          throw lost;
        }
      }

      // The host ties a wizard to its place, so another place is a new wizard with the same
      // answers. The old one stays until the new one is complete.
      async function relocate() {
        if (busy) return;
        busy = true;
        controls();
        let fresh = null;
        try {
          const pick = await invoke("host_pick_project_directory");
          const selection = trimmed(pick && pick.selection);
          if (!pick || pick.status !== "ok" || !selection) {
            setStatus(!pick || pick.status === "cancelled" ? "" : (pick.status === "error" && pick.message) || "這個位置不能用。請再選一次。");
            return;
          }
          const args = { locationKind: "new", selection, name: trimmed(collected.name), purpose: "" };
          fresh = (await invoke("wizard_begin", { args })).token;
          let view = null;
          for (const step of STEPS.slice(0, -1)) {
            const patch = buildPatch(step.key, collected);
            view = (await invoke("wizard_apply_step", { args: { token: fresh, step: step.key, patch } })).view;
          }
          const old = token;
          token = fresh;
          fresh = old;
          lastView = view;
          render();
        } catch (err) {
          setStatus("位置沒有改變。" + (lost && !hostMessage(err) ? lost.message : beforeCreation(err)));
        } finally {
          // Whichever of the two is not in use any more.
          if (fresh) await invoke("wizard_cancel", { args: { token: fresh } }).catch(() => {});
          busy = false;
          if (closed && !settled) await abort();
          else controls();
        }
      }

      async function onNext() {
        if (busy) return;
        busy = true;
        controls();
        let failure = null;
        try {
          const res = await applyCurrentStep();
          if (closed) return;
          const last = index === STEPS.length - 1;
          if (!res.validation.ok) {
            const bad = res.validation.invalidField || "輸入";
            setStatus(res.validation.message || "此步驟驗證未通過（" + bad + "）。請修正後再繼續。");
            // Basics name is required; other steps may still advance with partial data.
            if (STEPS[index].key === "basics") {
              busy = false;
              controls();
              return;
            }
          }
          if (last) {
            const result = await commit();
            if (result) {
              finish(result);
              return;
            }
          } else {
            index += 1;
            render();
          }
        } catch (err) {
          // Once the project may exist, only a clear answer of the host says anything else.
          const answered = hostMessage(err) && err.code !== "session-ended";
          failure = lost && !answered ? lost : Object.assign(new Error(beforeCreation(err)), { name: "" });
          setStatus(failure.message);
        } finally {
          if (closed && !settled) {
            // Nobody can see the status line any more: let the caller report a failure.
            await release();
            finish(failure ? Promise.reject(failure) : null);
          } else if (!settled) {
            busy = false;
            controls();
          }
        }
      }

      // Enter in a single-line field is the next button, except that it never creates the
      // project. Text areas, buttons and IME composition (keyCode 229) keep native behaviour.
      async function onEnter(e) {
        if (e.key !== "Enter" || e.isComposing || e.keyCode === 229) return;
        if (e.target.tagName !== "INPUT" || e.target.type !== "text") return;
        e.preventDefault();
        if (e.repeat || index === STEPS.length - 1) return;
        const from = index;
        await onNext();
        // The field that had focus is gone; keep the keyboard inside the new step.
        if (!settled && index !== from) (q("fields").querySelector("input, textarea") || q("preview")).focus();
      }

      q("next").onclick = onNext;
      q("relocate").onclick = relocate;
      q("back").onclick = () => {
        if (busy || index === 0) return;
        readFields();
        index -= 1;
        render();
      };
      q("cancel").onclick = () => abort("已取消新增專案。");
      dialog.addEventListener("cancel", (e) => {
        // Esc / native dismiss → treat as abort (release host state).
        e.preventDefault();
        abort("已取消新增專案。");
      });
      dialog.addEventListener("keydown", onEnter);
      dialog.addEventListener("close", () => {
        // Closed by anything else (the browser forces it on repeated Esc). If a request is
        // running, onNext / abort finish the wizard once the host has answered.
        if (settled) return;
        closed = true;
        abort();
      });

      render();
      dialog.showModal();
    });
  }

  /**
   * Launch the six-step wizard for a new project with the given `name` in the folder
   * that `selection` of host_pick_project_directory stands for. Returns
   * {status:"ok", path} after a successful commit, or null if the user cancels. The caller (app.js) binds the returned path like any
   * open/new project pick.
   */
  async function run(opts) {
    const selection = trimmed(opts && opts.selection);
    const name = trimmed(opts && opts.name);
    if (!hasInvoke()) {
      global.alert("新專案精靈需要正式 Tauri IPC（瀏覽器模式無法建立本機專案）。");
      return null;
    }
    if (!selection || !name) {
      global.alert("新增專案需要先選擇資料夾並輸入名稱。請再試一次。");
      return null;
    }
    let begin;
    try {
      begin = await invoke("wizard_begin", {
        args: { locationKind: "new", selection, name, purpose: "" },
      });
    } catch (err) {
      global.alert("無法開始新專案精靈：" + beforeCreation(err));
      return null;
    }
    return presentWizard(begin.token, name);
  }

  const api = { run, buildPatch, previewText, STEPS };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  global.ProjectWizardUI = api;
})(typeof window !== "undefined" ? window : globalThis);
