// What read and wrote the design of .ess and .esui before PD-DESIGN-FILE-LOSS-01, unchanged.
// Only for design-file-compat.test.cjs: whatever this opened has to stay openable.

  function buildDesignSguiJson() {
    const doc = designDoc && typeof designDoc === "object" ? designDoc : blankDesignDoc();
    const copy = JSON.parse(JSON.stringify(doc));
    copy.format = "eluslot.esui";
    copy.formatVersion = copy.formatVersion || 1;
    copy.product_pass = false;
    if (!copy.meta) copy.meta = {};
    copy.meta.updatedAt = new Date().toISOString();
    copy.meta.encoding = "json";
    return JSON.stringify(copy, null, 2);
  }

  function sceneFromBundleTexts(workText, archText, designText) {
    const work = JSON.parse(String(workText || ""));
    if (!work || (work.format !== "eluslot.es" && work.format !== "sgenaxis.sg" && !work.board)) {
      throw new Error("invalid default.es");
    }
    const arch = archDocFromXml(archText);
    if (!arch) throw new Error("default.esml parse failed");
    /* 內部仍走 DesignDoc；format 可為 eluslot.esui／sgenaxis.sgui／sgenaxis.design */
    const design = JSON.parse(String(designText || ""));
    if (!design || !Array.isArray(design.nodes)) {
      throw new Error("invalid default.esui");
    }
    return { meta: work.meta || {}, board: work.board || null, arch: arch, design: design };
  }

  function applySceneSgsXml(scene, opts) {
    const keepArch = !!(opts && opts.keepArch);
    const keepDesign = !!(opts && opts.keepDesign);
    const savedArch = archDocToXml(scene.arch);
    let shown = null;
    withSceneDirtySuppressed(function () {
      if (scene.meta && scene.meta.boardFilter) {
        boardFilter = scene.meta.boardFilter;
      }
      sceneBoard = scene.board || null;
      if (!(opts && opts.keepBoard)) renderBoard(sceneBoard);
      if (!keepArch) {
        applyArchDoc(scene.arch);
        persistArchDraft();
      }
      shown = retainUiExclusiveNodes(scene.design);
      if (!shown.meta) shown.meta = {};
      if (keepDesign) return;
      designDoc = shown;
      const g =
        designDoc.meta.gridSize != null
          ? Number(designDoc.meta.gridSize)
          : DESIGN_GRID_DEFAULT;
      setDesignGridPx(g, { quiet: true });
      const root = formRootNode();
      if (root && root.props) {
        setDesignFormSize(root.props.w, root.props.h, { quiet: true });
      }
      renderDesignCanvas();
      fillDesignProps();
    });
    if (!keepArch && !keepDesign) {
      clearSceneDirty();
      return;
    }
    savedDesign = JSON.stringify(shown);
    designDirty = keepDesign;
    writeArchRecord(keepArch, savedArch);
    markSceneDirty();
  }

  function designNodeToXml(n) {
    if (!n || typeof n !== "object") return "";
    let xml =
      "      <node" +
      archAttr("id", n.id || "") +
      archAttr("type", n.type || "") +
      archAttr("parentId", n.parentId == null ? "" : String(n.parentId)) +
      ">\n";
    const props = n.props && typeof n.props === "object" ? n.props : {};
    xml += "        <props";
    Object.keys(props).forEach(function (k) {
      const v = props[k];
      if (v == null || typeof v === "object") return;
      xml += archAttr(k, String(v));
    });
    xml += " />\n";
    Object.keys(props).forEach(function (k) {
      const v = props[k];
      if (v == null || typeof v !== "object") return;
      xml +=
        "        <prop" +
        archAttr("name", k) +
        ' encoding="json"><![CDATA[' +
        JSON.stringify(v) +
        "]]></prop>\n";
    });
    if (n.bddHint) xml += xmlTextEl("bddHint", n.bddHint);
    if (n.tddHint) xml += xmlTextEl("tddHint", n.tddHint);
    if (Array.isArray(n.behaviorHints) && n.behaviorHints.length) {
      xml += "        <behaviorHints>\n";
      n.behaviorHints.forEach(function (h) {
        xml += "          <hint>" + escapeXml(String(h)) + "</hint>\n";
      });
      xml += "        </behaviorHints>\n";
    }
    xml += "      </node>\n";
    return xml;
  }

  function sceneDocToSgsXml() {
    const board = boardForScene();
    const design =
      designDoc && typeof designDoc === "object" ? designDoc : blankDesignDoc();
    const archXml = stripXmlDeclaration(
      typeof archDocToXml === "function"
        ? archDocToXml(archDoc)
        : "<eluslotArch/>"
    );
    let xml = '<?xml version="1.0" encoding="UTF-8"?>\n';
    xml +=
      '<eluslotScene format="eluslot.ess" formatVersion="1" encoding="xml">\n';
    xml +=
      "  <meta" +
      archAttr("savedAt", new Date().toISOString()) +
      archAttr("boardFilter", boardFilter || "overview") +
      archAttr("product_pass", "false") +
      archAttr("sgbCompat", "default.es+default.esml+default.esui") +
      " />\n";
    xml += '  <work format="eluslot.es" encoding="xml">\n';
    xml +=
      "    <board" +
      archAttr(
        "active_run_id",
        board.active_run_id == null ? "" : String(board.active_run_id)
      ) +
      ">\n";
    (board.tasks || []).forEach(function (t) {
      xml += boardTaskToXml(t);
    });
    xml += "    </board>\n";
    xml += "  </work>\n";
    xml += '  <architecture encoding="xml">\n';
    xml +=
      archXml
        .split("\n")
        .map(function (line) {
          return line ? "    " + line : line;
        })
        .join("\n") +
      (archXml.endsWith("\n") ? "" : "\n");
    xml += "  </architecture>\n";
    xml += '  <design format="eluslot.esui" encoding="xml">\n';
    const dm = design.meta || {};
    xml +=
      "    <meta" +
      archAttr("title", dm.title || "") +
      archAttr("updatedAt", dm.updatedAt || new Date().toISOString()) +
      archAttr("targetStack", dm.targetStack || "") +
      archAttr(
        "gridSize",
        dm.gridSize != null ? String(dm.gridSize) : ""
      ) +
      archAttr("formSize", dm.formSize || "") +
      " />\n";
    xml += "    <nodes>\n";
    (design.nodes || []).forEach(function (n) {
      xml += designNodeToXml(n);
    });
    xml += "    </nodes>\n";
    if (design.selection) {
      xml += xmlTextEl("selection", design.selection);
    }
    xml +=
      "    <product_pass>" +
      (design.product_pass ? "true" : "false") +
      "</product_pass>\n";
    xml += "  </design>\n";
    xml += "</eluslotScene>\n";
    return xml;
  }

  function designFromSgsDesign(designEl) {
    const metaEl = designEl && designEl.querySelector(":scope > meta");
    const doc = {
      format: "eluslot.esui",
      formatVersion: 1,
      meta: {
        title: metaEl ? archXmlAttr(metaEl, "title", "Untitled Form") : "Untitled Form",
        updatedAt: metaEl ? archXmlAttr(metaEl, "updatedAt", "") : "",
        targetStack: metaEl
          ? archXmlAttr(metaEl, "targetStack", "vanilla-tauri")
          : "vanilla-tauri",
        gridSize: metaEl
          ? Number(archXmlAttr(metaEl, "gridSize", String(DESIGN_GRID_DEFAULT))) ||
            DESIGN_GRID_DEFAULT
          : DESIGN_GRID_DEFAULT,
        formSize: metaEl ? archXmlAttr(metaEl, "formSize", "800x600") : "800x600",
        encoding: "xml",
      },
      nodes: [],
      selection: "node-form-root",
      product_pass: false,
    };
    if (!designEl) return doc;
    designEl.querySelectorAll(":scope > nodes > node").forEach(function (nel) {
      const node = {
        id: archXmlAttr(nel, "id", ""),
        type: archXmlAttr(nel, "type", "Form"),
        parentId: (function () {
          const p = archXmlAttr(nel, "parentId", "");
          return p === "" ? null : p;
        })(),
        props: {},
        bddHint: "",
        tddHint: "",
        behaviorHints: [],
      };
      const propsEl = nel.querySelector(":scope > props");
      if (propsEl && propsEl.attributes) {
        Array.prototype.forEach.call(propsEl.attributes, function (attr) {
          const name = attr.name;
          const raw = attr.value;
          if (raw === "true" || raw === "false") {
            node.props[name] = raw === "true";
          } else if (raw !== "" && !Number.isNaN(Number(raw)) && /^-?\d+(\.\d+)?$/.test(raw)) {
            node.props[name] = Number(raw);
          } else {
            node.props[name] = raw;
          }
        });
      }
      nel.querySelectorAll(':scope > prop[encoding="json"]').forEach(function (pel) {
        const name = archXmlAttr(pel, "name", "");
        if (!name) return;
        try {
          node.props[name] = JSON.parse((pel.textContent || "").trim() || "null");
        } catch (_e) {
          /* ignore */
        }
      });
      const bddEl = nel.querySelector(":scope > bddHint");
      const tddEl = nel.querySelector(":scope > tddHint");
      if (bddEl) node.bddHint = (bddEl.textContent || "").trim();
      if (tddEl) node.tddHint = (tddEl.textContent || "").trim();
      nel.querySelectorAll(":scope > behaviorHints > hint").forEach(function (h) {
        node.behaviorHints.push((h.textContent || "").trim());
      });
      if (node.id && isUiExclusiveNodeType(node.type)) {
        node.scope = "ui";
        node.uiExclusive = true;
        doc.nodes.push(node);
      }
    });
    const selEl = designEl.querySelector(":scope > selection");
    if (selEl) doc.selection = (selEl.textContent || "").trim() || doc.selection;
    const ppEl = designEl.querySelector(":scope > product_pass");
    if (ppEl) {
      doc.product_pass = (ppEl.textContent || "").trim() === "true";
    }
    if (!doc.nodes.length) {
      return blankDesignDoc();
    }
    return doc;
  }

  function sceneDocFromSgsXml(xmlText) {
    const raw = String(xmlText || "").trim();
    if (!raw) return null;
    let docXml;
    try {
      docXml = new DOMParser().parseFromString(raw, "application/xml");
    } catch (_e) {
      return null;
    }
    if (docXml.querySelector("parsererror")) return null;
    const root =
      docXml.querySelector("eluslotScene") ||
      docXml.querySelector("sgenaxisScene") ||
      docXml.documentElement;
    const rootTag = String(root && root.tagName ? root.tagName : "").toLowerCase();
    if (!root || (rootTag !== "eluslotscene" && rootTag !== "sgenaxisscene")) {
      return null;
    }
    const metaEl = root.querySelector(":scope > meta");
    const workEl = root.querySelector(":scope > work");
    const archWrap = root.querySelector(":scope > architecture");
    const designEl = root.querySelector(":scope > design");
    const archRoot =
      (archWrap &&
        (archWrap.querySelector("eluslotArch") ||
          archWrap.querySelector("sgenaxisArch"))) ||
      root.querySelector("eluslotArch") ||
      root.querySelector("sgenaxisArch");
    if (!archRoot) return null;
    const archXml =
      '<?xml version="1.0" encoding="UTF-8"?>\n' +
      new XMLSerializer().serializeToString(archRoot);
    const arch = archDocFromXml(archXml);
    if (!arch) return null;
    return {
      meta: {
        boardFilter: metaEl
          ? archXmlAttr(metaEl, "boardFilter", "overview")
          : "overview",
        savedAt: metaEl ? archXmlAttr(metaEl, "savedAt", "") : "",
      },
      board: boardFromSgsWork(workEl),
      arch: arch,
      design: designFromSgsDesign(designEl),
    };
  }
