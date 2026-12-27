(function (global) {
  "use strict";

  // PD-UNSAVED-CLOSE-01: a save may only replace what the content in memory came from.
  // Remembers which files the content was loaded from or saved to, and with which text. A
  // file with another text, whoever wrote it, is replaced only after a question and a copy.
  // The host compares again and makes the copy when it writes; here are only the questions.

  // Only tells whether a file is still the same after a restart, so it need not be secure.
  function hash(text) {
    let a = 0xdeadbeef;
    let b = 0x41c6ce57;
    for (let i = 0; i < text.length; i += 1) {
      const c = text.charCodeAt(i);
      a = Math.imul(a ^ c, 2654435761);
      b = Math.imul(b ^ c, 1597334677);
    }
    a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
    b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
    return text.length + "-" + (b >>> 0).toString(16) + "-" + (a >>> 0).toString(16);
  }

  /** The host refuses to replace a file that does not have the expected text. */
  const changed = (err) => /檔案已變更/.test(String((err && err.message) || err));

  /**
   * `disk`:
   *   root()                       the project that is open now
   *   read(rel)                    the text; null if there is no such file; rejects otherwise
   *   write(rel, text, expected, backup)
   *                                replaces a file that still has the text `expected` (null:
   *                                there is no file), with a copy of it if `backup`; gives
   *                                { backup: its name, text: what was written if not `text` }
   *   confirm(rels, again)         whether these files may be replaced after a copy was made;
   *                                again: they were changed while the user was asked
   */
  function create(disk) {
    let project = null; // { root, kind, ready, reason, texts: { rel: text or null } }
    let saving = false;

    function begin(kind) {
      project = { root: disk.root(), kind: kind, ready: false, reason: "專案場景還在載入，請稍候再存檔。", texts: {} };
    }
    function loaded(kind, texts) {
      project = { root: disk.root(), kind: kind, ready: true, texts: { ...texts } };
    }
    /** What is in memory did not come from this project. */
    function keep(kind) {
      loaded(kind, {});
    }
    function fail(err) {
      project.reason = "專案場景沒有載入，存檔會蓋掉它：" + String((err && err.message) || err);
    }
    const isReady = () => !!project && project.ready && project.root === disk.root();

    function check() {
      if (isReady()) return;
      throw new Error(
        project && project.root === disk.root()
          ? project.reason
          : "專案場景還沒有載入。請先按「開啟場景」。"
      );
    }

    /** `files`: [{ rel, text }]. Rejects with the reason and leaves the files as they are. */
    async function save(kind, files) {
      check();
      if (saving) throw new Error("正在存檔，請稍候。");
      saving = true;
      try {
        const target = project;
        const found = {};
        for (const f of files) found[f.rel] = await disk.read(f.rel);
        const foreign = files
          .map((f) => f.rel)
          .filter((rel) => found[rel] !== null && found[rel] !== target.texts[rel]);
        if (foreign.length && !(await disk.confirm(foreign, false))) {
          throw new Error("已取消，檔案沒有變更。");
        }
        const backups = [];
        const done = [];
        let result = null;
        for (const f of files) {
          let backup = foreign.includes(f.rel);
          for (let written = false; !written; ) {
            if (target !== project || !isReady()) throw new Error("專案已變更，沒有存檔。");
            try {
              result = await disk.write(f.rel, f.text, found[f.rel], backup);
              written = true;
            } catch (err) {
              if (!changed(err)) throw err;
              // The answer was about another content, so it does not count for this one.
              found[f.rel] = await disk.read(f.rel);
              if (!(await disk.confirm([f.rel], true))) {
                throw new Error(
                  "已取消，沒有覆蓋 " + f.rel + "。" + (done.length ? "已經存檔：" + done.join("、") + "。" : "")
                );
              }
              backup = true;
            }
          }
          target.texts[f.rel] = result && typeof result.text === "string" ? result.text : f.text;
          if (result && result.backup) backups.push(result.backup);
          done.push(f.rel);
        }
        target.kind = kind;
        return { result: result, backups: backups };
      } finally {
        saving = false;
      }
    }

    /** For the next start: { root, kind, files: { rel: hash } }; null while that is not known. */
    function origin() {
      if (!isReady()) return null;
      const files = {};
      for (const rel of Object.keys(project.texts)) {
        files[rel] = project.texts[rel] === null ? null : hash(project.texts[rel]);
      }
      return { root: project.root, kind: project.kind, files: files };
    }

    /** Of the files on disk, those that `from`, an earlier origin(), was still made from. */
    function same(from, texts) {
      const known = {};
      if (!from || from.root !== disk.root() || !from.files) return known;
      for (const rel of Object.keys(texts)) {
        if (texts[rel] !== null && from.files[rel] === hash(texts[rel])) known[rel] = texts[rel];
      }
      return known;
    }

    return { begin, loaded, keep, fail, isReady, check, save, origin, same };
  }

  const api = { create };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  global.SceneFiles = api;
})(typeof window !== "undefined" ? window : globalThis);
