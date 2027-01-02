(function (global) {
  "use strict";

  // PD-DESIGN-FILE-LOSS-01: what a design file may contain, and what a save would lose.
  // Nothing of a design goes away without a word. Only a file that is really damaged or has a
  // newer formatVersion is refused. Everything else opens: what this version does not know is
  // kept, and what cannot be kept is listed before a save.

  const FORMAT = "sgenaxis.design"; // in memory and in .sgendesign
  const FORMATS = [FORMAT, "eluslot.esui", "sgenaxis.sgui"];
  const KEPT = "檔案保持原樣。";
  const MAX_DEPTH = 200;

  const isObject = (v) => !!v && typeof v === "object" && !Array.isArray(v);
  const isText = (v) => typeof v === "string";
  const isNumber = (v) => typeof v === "number" && Number.isFinite(v);
  const isFlag = (v) => typeof v === "boolean";
  const has = (o, key) => Object.prototype.hasOwnProperty.call(o, key);

  /** The same fields as the host allows in .sgendesign. */
  const FIELDS = {
    root: ["format", "formatVersion", "meta", "nodes", "selection", "product_pass"],
    meta: ["title", "updatedAt", "targetStack", "gridSize", "formSize", "guides"],
    guides: ["v", "h"],
    node: ["id", "type", "parentId", "props", "properties", "bddHint", "tddHint", "behaviorHints", "scope", "uiExclusive"],
  };
  /** Of a .ess: the elements and attributes that are not known, for the next .ess. */
  const XML = "xmlExtra";
  const unknownKeys = (o, type) => (isObject(o) ? Object.keys(o).filter((k) => !FIELDS[type].includes(k) && o[k] !== undefined) : []);

  const unknown = (where) =>
    new Error("設計檔裡有這一版不認得的內容（" + where + "），可能是較新版本的 App 存的，所以沒有使用。" + KEPT);
  const damaged = (where) => new Error("設計檔的內容損毀（" + where + "），所以沒有使用。" + KEPT);
  const newer = (version) =>
    new Error("這個檔案的格式版本是 " + version + "，這一版的 App 只認得版本 1，所以沒有使用。" + KEPT);

  /** The value of JSON text in a file. */
  function parse(text, where) {
    try {
      return JSON.parse(text);
    } catch {
      throw damaged(where + " 不是完整的 JSON");
    }
  }

  // ── A design that was read ───────────────────────────────────────────────

  const brief = (v) => String(isText(v) ? v : JSON.stringify(v)).slice(0, 40);
  const deeper = (v, left) => !!v && typeof v === "object" && (left === 0 || Object.values(v).some((x) => deeper(x, left - 1)));

  /** What was found in a file: `leftOut` cannot be kept, `kept` is not known, `fixed` was made readable. */
  const newReading = () => ({ doc: null, leftOut: [], kept: [], fixed: [] });

  /** Throws if `version` of a file is newer than this one. Anything that is no version counts as 1. */
  function checkVersion(version, reading) {
    if (version === undefined || version === null || version === "") return;
    const n = isText(version) || isNumber(version) ? Number(version) : NaN;
    if (n > 1) throw newer(version);
    if (n !== 1) reading.fixed.push("格式版本「" + brief(version) + "」看不懂，當成版本 1");
  }

  /**
   * Makes the design `doc` of a file one that the editor can use, and keeps as much of it as
   * possible. null means that something is not set.
   */
  function take(doc, reading) {
    const r = reading || newReading();
    if (!isObject(doc) || !Array.isArray(doc.nodes)) throw damaged("沒有 nodes");
    if (deeper(doc, MAX_DEPTH)) throw damaged("層數太多");
    checkVersion(doc.formatVersion, r);
    r.doc = doc;
    const known = (o, type, where) => unknownKeys(o, type).forEach((k) => {
      if (k !== XML) r.kept.push(where + k);
      else if (!reading) r.kept.push(where + "XML 內容");
    });
    const text = (o, key, name) => {
      const v = o[key];
      if (v === undefined || isText(v)) return;
      delete o[key];
      if (isNumber(v) || isFlag(v)) {
        o[key] = String(v);
        r.fixed.push(name + "改成文字");
      } else if (v !== null) r.leftOut.push(name + "（" + brief(v) + "）");
    };
    const object = (o, key, name) => {
      const v = o[key];
      if (v === undefined || isObject(v)) return;
      delete o[key];
      if (v !== null) r.leftOut.push(name + "（" + brief(v) + "）");
    };

    if (doc.format !== undefined && !FORMATS.includes(doc.format)) r.fixed.push("格式「" + brief(doc.format) + "」不認得，當成介面設計");
    if (doc.product_pass === true) r.fixed.push("檔案標示為已驗收，已改回未驗收");
    doc.format = FORMAT;
    doc.formatVersion = 1;
    doc.product_pass = false;
    text(doc, "selection", "選取的元件");
    object(doc, "meta", "整份設計的 meta");
    if (!doc.meta) doc.meta = {};
    const meta = doc.meta;
    delete meta.encoding;
    for (const key of ["title", "updatedAt", "targetStack", "formSize"]) text(meta, key, META_NAMES[key]);
    if (meta.gridSize === null) delete meta.gridSize;
    object(meta, "guides", "參考線");
    if (meta.guides) {
      for (const key of FIELDS.guides) {
        const found = meta.guides[key];
        if (found != null && !Array.isArray(found)) r.leftOut.push("參考線 " + key + "（" + brief(found) + "）");
        meta.guides[key] = (Array.isArray(found) ? found : []).flatMap((v) => {
          if (isNumber(v)) return [v];
          if (isText(v) && v.trim() && Number.isFinite(Number(v))) return [Number(v)];
          if (v !== null) r.leftOut.push("參考線 " + key + " 的 " + brief(v));
          return [];
        });
      }
      known(meta.guides, "guides", "參考線的 ");
    }
    known(doc, "root", "整份設計的 ");
    known(meta, "meta", "整份設計的 ");

    doc.nodes = doc.nodes.filter((n, i) => {
      if (!isObject(n) && n !== null) r.leftOut.push("第 " + (i + 1) + " 個元件（" + brief(n) + "）");
      return isObject(n);
    });
    const ids = new Set(doc.nodes.map((n) => String(n.id)));
    let next = 1;
    for (const n of doc.nodes) {
      const name = nameOf(n), where = name + "的 ";
      object(n, "props", where + "props");
      if (!n.props) n.props = {};
      object(n, "properties", where + "種類屬性");
      for (const key of ["id", "type", "bddHint", "tddHint"]) text(n, key, where + NODE_NAMES[key]);
      if (n.parentId !== null) text(n, "parentId", where + NODE_NAMES.parentId);
      if (!n.id) {
        while (ids.has("node-" + next)) next += 1;
        n.id = "node-" + next;
        ids.add(n.id);
        r.fixed.push(name + "沒有識別碼，已補上 " + n.id);
      }
      if (!n.type) {
        n.type = "Form"; // as before
        r.fixed.push(name + "沒有類型，當成 Form");
      }
      if (isText(n.behaviorHints)) n.behaviorHints = [n.behaviorHints];
      const hints = n.behaviorHints;
      if (hints != null && !Array.isArray(hints)) r.leftOut.push(where + NODE_NAMES.behaviorHints + "（" + brief(hints) + "）");
      n.behaviorHints = (Array.isArray(hints) ? hints : []).flatMap((h) => {
        if (h === null) return [];
        if (!isObject(h) && !Array.isArray(h)) return [String(h)];
        r.leftOut.push(where + NODE_NAMES.behaviorHints + "（" + brief(h) + "）");
        return [];
      });
      // The editor sets both for every component that it shows.
      if (!isText(n.scope)) delete n.scope;
      if (!isFlag(n.uiExclusive)) delete n.uiExclusive;
      known(n, "node", where);
    }
    return r;
  }

  /**
   * The design of `reading` as the editor shows it. `leftOut`: what is not taken over;
   * `notes`: what else the user should know.
   */
  function adopt(reading, isUiType, namesOf) {
    const { doc, kept, fixed } = reading;
    const others = doc.nodes.filter((n) => !isUiType(n.type)).map((n) => nameOf(n) + "（" + n.type + "，不是介面元件）");
    const leftOut = reading.leftOut.concat(others);
    const extra = [];
    for (const n of doc.nodes) {
      if (!isUiType(n.type)) continue;
      const names = namesOf(n.type);
      for (const key of Object.keys(n.properties || {})) if (!names.includes(key)) extra.push(nameOf(n) + "的 " + key);
    }
    const notes = [];
    if (fixed.length) notes.push(list(fixed));
    if (leftOut.length) notes.push("沒有放進編輯器、存檔前會再詢問：" + list(leftOut));
    if (kept.length) notes.push("這一版不認得、會原樣保留的內容：" + list(kept));
    if (extra.length) notes.push("這一版沒有欄位、會原樣保留的屬性：" + list(extra));
    return { doc, leftOut, notes };
  }

  const nameOf = (n) => "「" + brief((isObject(n.props) && n.props.name) || n.id || n.type || "沒有名稱的元件") + "」";
  const list = (items) => items.slice(0, 5).join("、") + (items.length > 5 ? " 等 " + items.length + " 項" : "");

  // ── Before a save ────────────────────────────────────────────────────────

  const META = { title: "Untitled Form", targetStack: "vanilla-tauri", gridSize: 8, formSize: "800x600" };
  const META_NAMES = { title: "標題", targetStack: "目標技術", gridSize: "格距", formSize: "表單尺寸", updatedAt: "更新時間" };
  const NODE = { id: "", type: "", parentId: null, bddHint: "", tddHint: "", behaviorHints: [] };
  const NODE_NAMES = { id: "識別碼", type: "類型", parentId: "上層元件", bddHint: "BDD 註記", tddHint: "TDD 註記", behaviorHints: "行為提示" };

  function equal(a, b) {
    if (Object.is(a, b) || (a === 0 && b === 0)) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object" || Array.isArray(a) !== Array.isArray(b)) return false;
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((k) => has(b, k) && equal(a[k], b[k]));
  }
  const own = (v, key, other) => (isObject(v) && has(v, key) && v[key] !== undefined ? v[key] : other);

  /** `doc` without what the host does not know, for .sgendesign. */
  function hostForm(doc) {
    const pick = (o, type) => {
      if (!isObject(o)) return o;
      const copy = {};
      for (const key of FIELDS[type]) if (has(o, key)) copy[key] = o[key];
      return copy;
    };
    const copy = pick(doc, "root");
    copy.meta = pick(doc.meta, "meta");
    if (copy.meta && copy.meta.guides) copy.meta.guides = pick(copy.meta.guides, "guides");
    copy.nodes = (doc.nodes || []).map((n) => pick(n, "node"));
    return copy;
  }

  /** What of `doc`, the design in memory, is not in `written`, the same design read back. */
  function differences(doc, written) {
    const lost = [];
    const compare = (a, b, defaults, names, where) => {
      for (const key of Object.keys(defaults)) {
        if (!equal(own(a, key, defaults[key]), own(b, key, defaults[key]))) lost.push(where + names[key]);
      }
    };
    const others = (a, b, type, where) => {
      for (const key of unknownKeys(a, type)) {
        if (!equal(a[key], own(b, key, undefined))) lost.push(where + " " + (key === XML ? "XML 內容" : key) + "（這一版不認得）");
      }
    };
    compare(doc.meta, written.meta, META, META_NAMES, "整份設計的");
    others(doc, written, "root", "整份設計的");
    others(doc.meta, written.meta, "meta", "整份設計的");
    const guides = own(doc.meta, "guides", {}), kept = own(written.meta, "guides", {});
    compare(guides, kept, { v: [], h: [] }, { v: "直的參考線", h: "橫的參考線" }, "");
    others(guides, kept, "guides", "參考線的");
    if (doc.selection && doc.selection !== written.selection) lost.push("目前選取的元件");
    (doc.nodes || []).forEach((a, i) => {
      const b = (written.nodes || [])[i];
      if (!b) return void lost.push("元件" + nameOf(a));
      const where = nameOf(a) + "的";
      compare(a, b, NODE, NODE_NAMES, where);
      others(a, b, "node", where);
      for (const part of ["props", "properties"]) {
        const values = own(a, part, {});
        for (const key of Object.keys(values)) {
          if (!equal(values[key], own(own(b, part, {}), key, undefined))) lost.push(where + "屬性 " + key);
        }
      }
    });
    return lost;
  }

  // ── XML ──────────────────────────────────────────────────────────────────

  // Characters that XML cannot contain in any way.
  const NOT_XML = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/g;
  const MARKS = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&apos;", "\t": "&#9;", "\n": "&#10;", "\r": "&#13;" };
  const fitsXml = (text) => text.search(NOT_XML) < 0;

  /** An attribute that a reader gets back as it is, also with spaces and new lines. */
  function attribute(name, text) {
    return " " + name + '="' + String(text).replace(NOT_XML, "").replace(/[&<>"'\t\n\r]/g, (c) => MARKS[c]) + '"';
  }
  /** JSON that may stand in CDATA. */
  function json(value) {
    return JSON.stringify(value)
      .replace(/\]\]>/g, "]]\\u003e")
      .replace(NOT_XML, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
  }
  function jsonElement(tag, attrs, value) {
    return "<" + tag + attrs + ' encoding="json"><![CDATA[' + json(value) + "]]></" + tag + ">\n";
  }
  /** Readers trim plain text, so anything that would not survive goes as JSON. */
  function textElement(tag, text) {
    if (text !== text.trim() || text.includes("\r") || !fitsXml(text)) return jsonElement(tag, "", text);
    return "<" + tag + ">" + text.replace(/[&<>"']/g, (c) => MARKS[c]) + "</" + tag + ">\n";
  }
  /** What a reader makes of an attribute of <props>. */
  function attributeValue(raw) {
    if (raw === "true" || raw === "false") return raw === "true";
    return /^-?\d+(\.\d+)?$/.test(raw) ? Number(raw) : raw;
  }
  const isAttribute = (key, value) =>
    /^(?!xml)[A-Za-z_][\w.-]*$/i.test(key) && fitsXml(String(value)) &&
    typeof value !== "object" && Object.is(attributeValue(String(value)), value);

  /** An own member, whatever its name is. */
  function put(target, key, value) {
    Object.defineProperty(target, key, { value, writable: true, enumerable: true, configurable: true });
  }

  /**
   * The values of `node` between <node> and </node>. Values that an attribute would change, such as the
   * text "5", get a <prop>; an earlier version of the App reads both.
   */
  function valuesToXml(node, indent) {
    const props = isObject(node.props) ? node.props : {};
    const keys = Object.keys(props).filter((k) => props[k] !== undefined);
    const plain = keys.filter((k) => isAttribute(k, props[k]));
    let xml = indent + "<props" + plain.map((k) => attribute(k, props[k])).join("") + " />\n";
    for (const k of keys) {
      if (!plain.includes(k)) xml += indent + jsonElement("prop", attribute("name", k), props[k]);
    }
    if (isObject(node.properties)) xml += indent + jsonElement("properties", "", node.properties);
    return xml;
  }
  // Unknown content of a .ess: { attrs: { name: text }, inside: [text | { comment } | { tag, attrs, inside }] }.

  /** The elements of <design>: their attributes, what is in them, and whether text belongs there. */
  const ELEMENTS = {
    design: { attrs: ["format", "formatVersion", "encoding"], inside: ["meta", "nodes", "selection", "product_pass"] },
    meta: { attrs: ["title", "updatedAt", "targetStack", "gridSize", "formSize"], inside: ["guides"] },
    nodes: { attrs: [], inside: ["node"] },
    node: { attrs: ["id", "type", "parentId"], inside: ["props", "prop", "properties", "bddHint", "tddHint", "behaviorHints"] },
    props: { attrs: null, inside: [] },
    behaviorHints: { attrs: [], inside: ["hint"] },
    prop: { attrs: ["name", "encoding"], inside: [], text: true },
    selection: { attrs: [], inside: [], text: true },
    product_pass: { attrs: [], inside: [], text: true },
    other: { attrs: ["encoding"], inside: [], text: true }, // guides, properties, the hints
  };
  const TYPE_OF = { design: "root", meta: "meta", node: "node" };
  const local = (name) => name.slice(name.indexOf(":") + 1);
  const prefixOf = (name) => (name.includes(":") ? name.slice(0, name.indexOf(":")) : "");
  const isDeclaration = (name) => name === "xmlns" || name.startsWith("xmlns:");

  /** The prefixes that are declared in `attrs`, on top of `outer`. */
  function declared(attrs, outer) {
    const scope = { ...outer };
    for (const name of Object.keys(attrs)) if (isDeclaration(name)) scope[name === "xmlns" ? "" : name.slice(6)] = attrs[name];
    return scope;
  }
  /** `node` of the file as it is kept; prefixes that are declared further out come with it. */
  function capture(node, outer) {
    if (node.nodeType === 8) return { comment: node.nodeValue };
    if (node.nodeType === 3 || node.nodeType === 4) return node.nodeValue;
    if (node.nodeType !== 1) return { tag: "?", attrs: {}, inside: [] };
    const attrs = {};
    for (const a of Array.from(node.attributes)) put(attrs, a.name, a.value);
    const scope = declared(attrs, outer);
    const need = (name, uri) => {
      const prefix = prefixOf(name);
      if (prefix === "xml" || (scope[prefix] || "") === (uri || "")) return;
      scope[prefix] = uri || "";
      attrs[prefix ? "xmlns:" + prefix : "xmlns"] = uri || "";
    };
    need(node.tagName, node.namespaceURI);
    for (const a of Array.from(node.attributes)) if (prefixOf(a.name) && !isDeclaration(a.name)) need(a.name, a.namespaceURI);
    const inside = [];
    for (const child of Array.from(node.childNodes)) {
      const kept = capture(child, scope);
      if (isText(kept) && isText(inside[inside.length - 1])) inside[inside.length - 1] += kept;
      else inside.push(kept);
    }
    return { tag: node.tagName, attrs, inside };
  }

  /** An element in parts: the children that are known, and what is not. */
  function open(el, type, outer) {
    const known = ELEMENTS[type];
    const attrs = {}, children = [], inside = [], texts = [];
    for (const a of Array.from(el.attributes)) if (known.attrs && !known.attrs.includes(a.name)) put(attrs, a.name, a.value);
    const scope = declared(attrs, outer);
    for (const child of Array.from(el.childNodes)) {
      if (child.nodeType === 1 && known.inside.includes(child.localName)) children.push(child);
      else if (child.nodeType === 3 || child.nodeType === 4) texts.push(child.nodeValue.trim());
      else inside.push(capture(child, scope));
    }
    const text = known.text ? "" : texts.filter(Boolean).join("\n");
    return { attrs, children, scope, inside: text ? [text, ...inside] : inside };
  }
  const describe = (part) => (isText(part) ? "文字（" + brief(part) + "）" : isText(part.comment) ? "註解（" + brief(part.comment.trim()) + "）" : part.tag === "?" ? "處理指令" : part.tag);

  /** Puts the unknown parts of an element into `owner`, the object made from it. */
  function keep(owner, type, parts, where, reading) {
    const inside = parts.inside.filter((part) => {
      if (part.tag === "?") {
        reading.leftOut.push(where + describe(part));
        return false;
      }
      if (part.tag !== "extra" || part.attrs.encoding !== "json" || !TYPE_OF[type]) return true;
      let values = null;
      try { values = JSON.parse(part.inside.join("")); } catch { /* kept as an element */ }
      const ours = isObject(values) && Object.keys(values).every((k) => k !== XML && !FIELDS[TYPE_OF[type]].includes(k) && !has(owner, k));
      if (ours) for (const k of Object.keys(values)) put(owner, k, values[k]);
      return !ours;
    });
    const names = Object.keys(parts.attrs);
    if (!names.length && !inside.length) return;
    const extra = owner[XML] || (owner[XML] = { attrs: {}, inside: [] });
    for (const name of names) {
      if (has(extra.attrs, name) && extra.attrs[name] !== parts.attrs[name]) reading.leftOut.push(where + name + "（" + brief(parts.attrs[name]) + "）");
      else put(extra.attrs, name, parts.attrs[name]);
    }
    extra.inside.push(...inside);
    reading.kept.push(...names.concat(inside.map(describe)).map((what) => where + what));
  }

  /** The design of the element <design>; without one it is empty. */
  function fromXml(el) {
    const r = newReading();
    const doc = { meta: {}, nodes: [] };
    const meta = doc.meta;
    if (el) {
      const attr = (name) => (el.hasAttribute(name) ? el.getAttribute(name) : undefined);
      if (attr("format")) doc.format = attr("format");
      doc.formatVersion = attr("formatVersion");
      checkVersion(doc.formatVersion, newReading());
      const parts = open(el, "design", {});
      keep(doc, "design", parts, "整份設計的 ", r);
      let nodes = null, selection;
      for (const child of parts.children) {
        const name = child.localName;
        if (name === "meta") {
          const own = open(child, "meta", parts.scope);
          for (const key of ELEMENTS.meta.attrs) {
            if (!child.hasAttribute(key)) continue;
            const value = child.getAttribute(key);
            if (has(meta, key) && meta[key] !== value) r.leftOut.push("第二個" + META_NAMES[key] + "（" + brief(value) + "）");
            else meta[key] = value;
          }
          keep(meta, "meta", own, "整份設計的 ", r);
          own.children.forEach((guides) => {
            const value = leaf(guides, "參考線", parts.scope, r);
            if (value === undefined) return;
            if (meta.guides !== undefined && !equal(meta.guides, value)) r.leftOut.push("第二組參考線");
            else meta.guides = value;
          });
        } else if (name === "nodes") {
          const own = open(child, "nodes", parts.scope);
          if (!nodes) nodes = {};
          keep(nodes, "nodes", own, "元件清單的 ", r);
          own.children.forEach((n) => doc.nodes.push(nodeFromXml(n, own.scope, r)));
        } else {
          loose(open(child, name, parts.scope), name + " 的 ", r);
          const text = (child.textContent || "").trim();
          if (name === "product_pass") doc.product_pass = doc.product_pass || text === "true";
          else if (selection && text !== selection) r.leftOut.push("第二個選取的元件（" + brief(text) + "）");
          else selection = text || selection;
        }
      }
      if (nodes && nodes[XML]) (doc[XML] || (doc[XML] = { attrs: {}, inside: [] })).nodes = nodes[XML];
      if (selection) doc.selection = selection;
    }
    const grid = meta.gridSize ? Number(meta.gridSize) : NaN;
    meta.gridSize = Number.isFinite(grid) ? grid : META.gridSize;
    doc.meta = { title: META.title, updatedAt: "", targetStack: META.targetStack, formSize: META.formSize, guides: { v: [], h: [] }, ...meta };
    if (!doc.selection) doc.selection = "node-form-root";
    return take(doc, r);
  }
  /** What is not known in an element that has no place for it. */
  function loose(parts, where, reading) {
    for (const what of Object.keys(parts.attrs).concat(parts.inside.map(describe))) reading.leftOut.push(where + what);
  }
  /** The value of an element with text or JSON; undefined if it cannot be read. */
  function leaf(el, name, outer, reading) {
    loose(open(el, "other", outer), name + "的 ", reading);
    const text = (el.textContent || "").trim();
    if (el.getAttribute("encoding") !== "json" && !["guides", "properties"].includes(el.localName)) return text;
    try {
      return JSON.parse(text);
    } catch {
      reading.leftOut.push(name + "（不是完整的 JSON）");
      return undefined;
    }
  }
  function nodeFromXml(el, outer, r) {
    const parts = open(el, "node", outer);
    const node = { id: el.getAttribute("id") || "", type: el.getAttribute("type") || "", parentId: el.getAttribute("parentId") || null, props: {}, bddHint: "", tddHint: "", behaviorHints: [] };
    const of = (...names) => parts.children.filter((c) => names.includes(c.localName));
    const values = (target, key, value, name) => {
      if (has(target, key) && !equal(target[key], value)) r.leftOut.push(name + "屬性 " + key + "（" + brief(value) + "）");
      else put(target, key, value);
    };
    const [first] = of("props");
    const name = nameOf({ ...node, props: { name: first && first.getAttribute("name") } }) + "的";
    for (const c of of("props")) {
      for (const a of Array.from(c.attributes)) values(node.props, a.name, attributeValue(a.value), name);
      loose(open(c, "props", parts.scope), name + " props 的 ", r);
    }
    for (const c of of("prop")) {
      const key = c.getAttribute("name"), text = (c.textContent || "").trim();
      loose(open(c, "prop", parts.scope), name + " prop 的 ", r);
      let value = text;
      if (c.getAttribute("encoding") === "json") {
        try { value = JSON.parse(text || "null"); } catch { value = undefined; }
      } else r.fixed.push(name + "屬性 " + key + " 當成文字");
      if (!key || value === undefined) {
        r.leftOut.push(name + "屬性 " + (key || "（prop 沒有名稱）") + "（" + brief(text) + "）");
        continue;
      }
      if (has(node.props, key) && !equal(node.props[key], value)) r.leftOut.push(name + "屬性 " + key + "（" + brief(node.props[key]) + "）");
      put(node.props, key, value);
    }
    for (const c of of("properties")) {
      const found = leaf(c, name + "種類屬性", parts.scope, r);
      if (!isObject(found)) {
        if (found != null) r.leftOut.push(name + "種類屬性（" + brief(found) + "）");
        continue;
      }
      if (!node.properties) node.properties = {};
      for (const key of Object.keys(found)) values(node.properties, key, found[key], name);
    }
    for (const c of of("bddHint", "tddHint")) {
      const key = c.localName, label = name + NODE_NAMES[key], text = leaf(c, label, parts.scope, r);
      if (text == null || text === "") continue;
      if (node[key]) r.fixed.push("兩個" + label + "合成一個");
      node[key] = (node[key] ? node[key] + "\n" : "") + (isText(text) ? text : JSON.stringify(text));
    }
    for (const c of of("behaviorHints")) {
      const own = open(c, "behaviorHints", parts.scope);
      loose(own, name + NODE_NAMES.behaviorHints + "的 ", r);
      for (const hint of own.children) {
        const text = leaf(hint, name + NODE_NAMES.behaviorHints, own.scope, r);
        if (text !== undefined) node.behaviorHints.push(text);
      }
    }
    keep(node, "node", parts, name + " ", r);
    return node;
  }

  /** What of a scene file itself is not known; a save does not write it. */
  function sceneExtras(docXml, root) {
    const SCENE = { attrs: ["format", "formatVersion", "encoding"], inside: ["meta", "work", "architecture", "design", "eluslotArch", "sgenaxisArch"] };
    const META_ATTRS = ["savedAt", "boardFilter", "product_pass", "sgbCompat"];
    const seen = new Set(), found = [];
    const attrs = (el, known, where) => Array.from(el.attributes).forEach((a) => {
      if (!known.includes(a.name) && !isDeclaration(a.name)) found.push(where + a.name);
    });
    attrs(root, SCENE.attrs, "場景檔的 ");
    for (const node of Array.from(docXml.childNodes).concat(Array.from(root.childNodes))) {
      if (node === root || node.nodeType === 10) continue;
      const name = node.nodeType === 1 ? node.localName : "";
      if (name && SCENE.inside.includes(name) && !seen.has(name)) {
        seen.add(name);
        if (name === "meta") attrs(node, META_ATTRS, "場景檔的 meta 的 ");
        continue;
      }
      const part = capture(node, {});
      if (!isText(part) || part.trim()) found.push("場景檔的 " + (seen.has(name) ? "第二個 " : "") + describe(part));
    }
    return found;
  }

  const fitsName = (name) => isText(name) && !/[\s<>&"'/=]/.test(name) && name !== "";
  const markup = (text) => text.replace(/[&<>\r]/g, (c) => MARKS[c]);
  const attributes = (attrs) => Object.keys(attrs).map((name) => attribute(name, attrs[name])).join("");
  function partToXml(part) {
    if (isText(part)) return markup(part);
    if (isText(part.comment)) return "<!--" + part.comment + "-->";
    const inside = part.inside.map(partToXml).join("");
    return "<" + part.tag + attributes(part.attrs) + (inside ? ">" + inside + "</" + part.tag + ">" : "/>");
  }
  const isPart = (part) =>
    (isText(part) && fitsXml(part)) ||
    (isObject(part) && (Object.keys(part).length === 1
      ? isText(part.comment) && fitsXml(part.comment) && !/--|-$/.test(part.comment)
      : Object.keys(part).length === 3 && fitsName(part.tag) && isParts(part)));
  const isParts = (v) =>
    isObject(v.attrs) && Object.keys(v.attrs).every((name) => fitsName(name) && isText(v.attrs[name]) && fitsXml(v.attrs[name])) &&
    Array.isArray(v.inside) && v.inside.every(isPart);

  /**
   * Whether `extra`, which may come from any file, can stand in the element `type` and changes
   * nothing else there. `around`: the declarations of the elements around it.
   */
  function fits(extra, type, around) {
    if (!isObject(extra) || !isParts(extra)) return false;
    const known = ELEMENTS[type];
    if (Object.keys(extra).some((k) => !["attrs", "inside"].includes(k))) return false;
    if (Object.keys(extra.attrs).some((name) => known.attrs.includes(name))) return false;
    if (extra.inside.some((part) => isText(part.tag) && known.inside.includes(local(part.tag)))) return false;
    const text = "<a" + around + "><a" + attributes(extra.attrs) + ">" + extra.inside.map(partToXml).join("") + "</a></a>";
    return !new DOMParser().parseFromString(text, "application/xml").querySelector("parsererror");
  }
  const declarations = (extra) => attributes(Object.fromEntries(Object.entries(extra.attrs).filter(([name]) => isDeclaration(name))));

  /**
   * What of `owner` this version does not know, for the element `type`: { attrs, inside, around }.
   * Content that is not XML goes as JSON.
   */
  function extraToXml(owner, type, indent, around) {
    const values = {};
    let extra = null, nodes = null;
    for (const key of unknownKeys(owner, TYPE_OF[type])) {
      if (key !== XML) {
        put(values, key, owner[key]);
        continue;
      }
      const { nodes: inNodes, ...own } = isObject(owner[XML]) ? owner[XML] : {};
      if (fits(own, type, around) && (inNodes === undefined || (type === "design" && fits(inNodes, "nodes", around + declarations(own))))) {
        extra = own;
        nodes = inNodes;
      } else values[XML] = owner[XML];
    }
    const lines = (parts) => parts.map((part) => indent + partToXml(part) + "\n").join("");
    return {
      attrs: extra ? attributes(extra.attrs) : "",
      inside: (extra ? lines(extra.inside) : "") + (Object.keys(values).length ? indent + jsonElement("extra", "", values) : ""),
      around: around + (extra ? declarations(extra) : "") + (nodes ? declarations(nodes) : ""),
      nodes: nodes ? { attrs: attributes(nodes.attrs), inside: lines(nodes.inside) } : { attrs: "", inside: "" },
    };
  }

  /** The tags of an XML text with their places; a document type declaration ends the list. */
  function* tags(text) {
    const SKIP = [["<!--", "-->"], ["<![CDATA[", "]]>"], ["<?", "?>"]];
    for (let at = text.indexOf("<"); at >= 0;) {
      const skip = SKIP.find(([start]) => text.startsWith(start, at));
      let end;
      if (skip) {
        end = text.indexOf(skip[1], at + skip[0].length);
        if (end < 0) return;
        end += skip[1].length;
      } else {
        if (text.startsWith("<!", at)) {
          yield { dtd: true };
          return;
        }
        const tag = /[^"'>]*(?:"[^"]*"[^"'>]*|'[^']*'[^"'>]*)*>/y;
        tag.lastIndex = at + 1;
        if (!tag.test(text)) return;
        end = tag.lastIndex;
        yield { at, end, close: text[at + 1] === "/", empty: text[end - 2] === "/", name: local(/^\/?([^\s/>]*)/.exec(text.slice(at + 1, end))[1]) };
      }
      at = text.indexOf("<", end);
    }
  }
  /** Only a real declaration counts, not the same letters in a text or a comment. */
  function hasDtd(text) {
    const first = tags(text).next().value;
    return !!first && !!first.dtd;
  }
  /** The text of the first child `name` of the root element, letter for letter. */
  function sectionOf(text, name) {
    let depth = 0, start = -1;
    for (const tag of tags(text)) {
      if (tag.dtd) return "";
      if (tag.close) depth -= 1;
      else if (depth === 1 && start < 0 && tag.name === name) start = tag.at;
      if (!tag.close && !tag.empty) depth += 1;
      if (start >= 0 && depth === 1) return text.slice(start, tag.end);
    }
    return "";
  }

  // ── What the host says ───────────────────────────────────────────────────

  /** The host's reason, for the user. */
  function reason(err) {
    const text = String((err && err.message) || err);
    const code = /(DESIGN_[A-Z_]+):([^`]*)$/.exec(text);
    const version = /unsupported formatVersion (\d+)/.exec(text);
    let found = null;
    if (version) found = newer(version[1]);
    else if (code && code[1] === "DESIGN_CODEC_UNKNOWN_FIELD") found = unknown(code[2]);
    else if (code && code[1] === "DESIGN_CODEC_DUPLICATE_KEY") found = damaged(code[2] + " 出現兩次");
    else if (code && code[1] === "DESIGN_CODEC_INVALID_FIELD") found = damaged(code[2]);
    else if (code && code[1] === "DESIGN_CODEC_RESOURCE_LIMIT") found = new Error("設計的內容超過檔案能存的大小（" + code[2] + "）。" + KEPT);
    else if (code && code[1] === "DESIGN_NUMBER_UNREPRESENTABLE") found = new Error("設計裡有無法精確保存的數字（" + code[2] + "）。" + KEPT);
    else if (/\.sgendesign JSON parse error|read \.sgendesign: .*utf-?8/i.test(text)) found = damaged(text.replace(/^.*?error: /, ""));
    else if (/invalid design format/.test(text)) found = new Error("這不是設計檔，或是這一版不認得的格式。" + KEPT);
    else if (/must not set product_pass=true/.test(text)) found = new Error("設計檔標示為已驗收；設計檔不能代表驗收，所以沒有使用。" + KEPT);
    return found ? found.message : text;
  }

  const api = {
    take, adopt, parse, checkVersion, newReading, differences, hostForm, attribute, jsonElement, textElement,
    valuesToXml, fromXml, sceneExtras, extraToXml, hasDtd, sectionOf, reason,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  global.DesignFiles = api;
})(typeof window !== "undefined" ? window : globalThis);
