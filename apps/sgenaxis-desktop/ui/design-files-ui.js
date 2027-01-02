(function (global) {
  "use strict";

  // PD-DESIGN-FILE-LOSS-01: what a design file may contain, and what a save would lose.
  // Nothing of a design goes away without a word: content that this version does not know is
  // refused, so the file stays as it is, and what a format cannot hold is listed before a save.

  const FORMAT = "sgenaxis.design"; // in memory and in .sgendesign
  const FORMATS = [FORMAT, "eluslot.esui", "sgenaxis.sgui"];
  const KEPT = "檔案保持原樣。";

  const isObject = (v) => !!v && typeof v === "object" && !Array.isArray(v);
  const isText = (v) => typeof v === "string";
  const isNumber = (v) => typeof v === "number" && Number.isFinite(v);
  const isList = (each) => (v) => Array.isArray(v) && v.every(each);
  const orNull = (test) => (v) => v === null || test(v);
  const isFlag = (v) => typeof v === "boolean";
  const anything = () => true;

  /** The same fields as the host allows in .sgendesign. */
  const FIELDS = {
    root: {
      format: isText, formatVersion: anything, meta: isObject, nodes: Array.isArray,
      selection: orNull(isText), product_pass: isFlag,
    },
    meta: {
      title: isText, updatedAt: isText, targetStack: isText, gridSize: orNull(anything), formSize: isText,
      guides: isObject, encoding: isText,
    },
    guides: { v: isList(isNumber), h: isList(isNumber) },
    node: {
      id: isText, type: isText, parentId: orNull(isText), props: isObject, properties: isObject,
      bddHint: isText, tddHint: isText, behaviorHints: isList(isText), scope: isText, uiExclusive: isFlag,
    },
  };
  const isProperty = (v) => isText(v) || isNumber(v) || isFlag(v);

  /** Attributes and elements of <design> in a scene file; true: the element may come again. */
  const ELEMENTS = {
    design: { attrs: ["format", "formatVersion", "encoding"], inside: { meta: false, nodes: false, selection: false, product_pass: false } },
    meta: { attrs: ["title", "updatedAt", "targetStack", "gridSize", "formSize"], inside: { guides: false } },
    guides: { attrs: ["encoding"], inside: {} },
    nodes: { attrs: [], inside: { node: true } },
    node: {
      attrs: ["id", "type", "parentId"],
      inside: { props: false, prop: true, properties: false, bddHint: false, tddHint: false, behaviorHints: false },
    },
    props: { attrs: null, inside: {} },
    prop: { attrs: ["name", "encoding"], inside: {} },
    properties: { attrs: ["encoding"], inside: {} },
    bddHint: { attrs: ["encoding"], inside: {} },
    tddHint: { attrs: ["encoding"], inside: {} },
    behaviorHints: { attrs: [], inside: { hint: true } },
    hint: { attrs: ["encoding"], inside: {} },
    selection: { attrs: [], inside: {} },
    product_pass: { attrs: [], inside: {} },
  };

  const unknown = (where) =>
    new Error("設計檔裡有這一版不認得的內容（" + where + "），可能是較新版本的 App 存的，所以沒有使用。" + KEPT);
  const damaged = (where) => new Error("設計檔的內容損毀（" + where + "），所以沒有使用。" + KEPT);
  const newer = (version) =>
    new Error("這個檔案的格式版本是 " + version + "，這一版的 App 只認得版本 1，所以沒有使用。" + KEPT);

  function checkFields(value, fields, at) {
    for (const key of Object.keys(value)) {
      if (!Object.prototype.hasOwnProperty.call(fields, key)) throw unknown(at + "/" + key);
      if (!fields[key](value[key])) throw damaged(at + "/" + key);
    }
  }

  /** Throws the reason if `doc`, read from a file, is not a design that this version knows. */
  function check(doc) {
    if (!isObject(doc) || !Array.isArray(doc.nodes)) throw damaged("沒有 nodes");
    if (doc.formatVersion !== undefined && doc.formatVersion !== 1) {
      throw isNumber(doc.formatVersion) && doc.formatVersion > 1 ? newer(doc.formatVersion) : damaged("/formatVersion");
    }
    if (doc.format !== undefined && !FORMATS.includes(doc.format)) throw unknown("format " + String(doc.format));
    checkFields(doc, FIELDS.root, "");
    if (doc.meta) {
      checkFields(doc.meta, FIELDS.meta, "/meta");
      if (doc.meta.guides) checkFields(doc.meta.guides, FIELDS.guides, "/meta/guides");
    }
    doc.nodes.forEach((node, i) => {
      const at = "/nodes/" + i;
      if (!isObject(node)) throw damaged(at);
      checkFields(node, FIELDS.node, at);
      if (!node.id || !node.type) throw damaged(at + (node.id ? "/type" : "/id"));
      for (const key of Object.keys(node.properties || {})) {
        if (!isProperty(node.properties[key])) throw damaged(at + "/properties/" + key);
      }
    });
    return doc;
  }

  /** The same for an element of a scene file, with all that is in it. */
  function checkElement(el) {
    const name = el.tagName;
    const known = ELEMENTS[name];
    for (const attr of Array.from(el.attributes)) {
      if (known.attrs && !known.attrs.includes(attr.name)) throw unknown(name + " 的 " + attr.name);
    }
    const seen = new Set();
    for (const child of Array.from(el.children)) {
      const again = known.inside[child.tagName];
      if (again === undefined) throw unknown(name + " 裡的 " + child.tagName);
      if (!again && seen.has(child.tagName)) throw damaged(name + " 裡有兩個 " + child.tagName);
      seen.add(child.tagName);
      checkElement(child);
    }
    return el;
  }

  /** The value of JSON text in a file. */
  function parse(text, where) {
    try {
      return JSON.parse(text);
    } catch {
      throw damaged(where + " 不是完整的 JSON");
    }
  }

  // ── A design that was read ───────────────────────────────────────────────

  /**
   * Makes `doc`, in the form of any of the files, the form in memory.
   * `leftOut`: what the editor does not take over; `notes`: what else the user should know.
   */
  function adopt(doc, isUiType, namesOf) {
    const notes = [];
    if (doc.product_pass === true) notes.push("檔案標示為已驗收，已改回未驗收");
    doc.format = FORMAT;
    doc.formatVersion = 1;
    doc.product_pass = false;
    if (doc.meta) {
      delete doc.meta.encoding;
      if (doc.meta.gridSize === null) delete doc.meta.gridSize;
      if (doc.meta.guides) doc.meta.guides = { v: [], h: [], ...doc.meta.guides };
    }
    const nodes = (doc.nodes || []).filter(isObject);
    const leftOut = nodes.filter((n) => !isUiType(n.type)).map((n) => nameOf(n) + "（" + n.type + "，不是介面元件）");
    const extra = [];
    for (const n of nodes) {
      if (!isUiType(n.type)) continue;
      const names = namesOf(n.type);
      for (const key of Object.keys(n.properties || {})) if (!names.includes(key)) extra.push(nameOf(n) + " 的 " + key);
    }
    if (leftOut.length) notes.push("沒有放進畫布：" + list(leftOut));
    if (extra.length) notes.push("這一版沒有欄位、會原樣保留的屬性：" + list(extra));
    return { doc, leftOut, notes };
  }

  const nameOf = (n) => "「" + String((n.props && n.props.name) || n.id || n.type) + "」";
  const list = (items) => items.slice(0, 5).join("、") + (items.length > 5 ? " 等 " + items.length + " 項" : "");

  // ── Before a save ────────────────────────────────────────────────────────

  const META = { title: "Untitled Form", targetStack: "vanilla-tauri", gridSize: 8, formSize: "800x600", guides: { v: [], h: [] } };
  const META_NAMES = { title: "標題", targetStack: "目標技術", gridSize: "格距", formSize: "表單尺寸", guides: "參考線" };
  const NODE = { id: "", type: "", parentId: null, bddHint: "", tddHint: "", behaviorHints: [] };
  const NODE_NAMES = { id: "識別碼", type: "類型", parentId: "上層元件", bddHint: "BDD 註記", tddHint: "TDD 註記", behaviorHints: "行為提示" };

  function equal(a, b) {
    if (Object.is(a, b) || (a === 0 && b === 0)) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object" || Array.isArray(a) !== Array.isArray(b)) return false;
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((k) => Object.prototype.hasOwnProperty.call(b, k) && equal(a[k], b[k]));
  }
  const own = (v, key, other) => (isObject(v) && Object.prototype.hasOwnProperty.call(v, key) && v[key] !== undefined ? v[key] : other);

  /** What of `doc`, the design in memory, is not in `written`, the same design read back. */
  function differences(doc, written) {
    const lost = [];
    const compare = (a, b, defaults, names, where) => {
      for (const key of Object.keys(defaults)) {
        if (!equal(own(a, key, defaults[key]), own(b, key, defaults[key]))) lost.push(where + names[key]);
      }
    };
    compare(doc.meta, written.meta, META, META_NAMES, "整份設計的");
    if (doc.selection && doc.selection !== written.selection) lost.push("目前選取的元件");
    (doc.nodes || []).forEach((a, i) => {
      const b = (written.nodes || [])[i];
      if (!b) return void lost.push("元件" + nameOf(a));
      const where = nameOf(a) + "的";
      compare(a, b, NODE, NODE_NAMES, where);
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
  function readText(el) {
    const text = (el.textContent || "").trim();
    return el.getAttribute("encoding") === "json" ? parse(text, el.tagName) : text;
  }

  /** What a reader makes of an attribute of <props>. */
  function attributeValue(raw) {
    if (raw === "true" || raw === "false") return raw === "true";
    return /^-?\d+(\.\d+)?$/.test(raw) ? Number(raw) : raw;
  }
  const isAttribute = (key, value) =>
    /^(?!xml)[A-Za-z_][\w.-]*$/i.test(key) && value !== "" && fitsXml(String(value)) &&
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
  function valuesFromXml(el, node) {
    for (const child of Array.from(el.children)) {
      if (child.tagName === "props") {
        for (const attr of Array.from(child.attributes)) put(node.props, attr.name, attributeValue(attr.value));
      } else if (child.tagName === "properties") {
        node.properties = parse(child.textContent, "properties");
      } else if (child.tagName === "prop") {
        put(node.props, child.getAttribute("name") || "", parse(child.textContent, "prop"));
      }
    }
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
    check, checkElement, parse, newer, adopt, differences, equal,
    attribute, jsonElement, textElement, readText, valuesToXml, valuesFromXml, reason,
  };
  if (typeof module !== "undefined" && module.exports) module.exports = api;
  global.DesignFiles = api;
})(typeof window !== "undefined" ? window : globalThis);
