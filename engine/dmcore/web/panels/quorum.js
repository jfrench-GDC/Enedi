/* RHSP panels for family: quorum. */
(function () {
  if (!window.DMPanels) return;
  const P = window.DMPanels;

  function quorum(state) {
    return (state && state.quorum) || {};
  }

  function desk(state) {
    const q = quorum(state);
    return q.desk || {};
  }

  function warrantLine(w) {
    const cites = (w.cites || []).join(", ") || (w.gap ? "GAP" : "—");
    return `${w.text || w.id} [${cites}]`;
  }

  function countPhrase(n, one, many) {
    return `${n} ${n === 1 ? one : many}`;
  }

  P.register("quorum", {
    // Replace the shared d20-ish base sheet entirely — Role/Attention only once.
    youReplace: true,
    you(pc) {
      pc = pc || {};
      const role = String(pc.role || "—");
      const attn = pc.attention != null ? String(pc.attention) : "—";
      const refresh = pc.refresh_attention != null ? String(pc.refresh_attention) : attn;
      let html = `<div class="hero-name">${P.esc(pc.name || "You")}</div>`
        + `<div class="stats">${P.stat("Role", role)}${P.stat("Attention", `${attn} / ${refresh}`)}</div>`;
      const stance = (pc.stance || []).map((s) => String(s || "").trim()).filter(Boolean);
      if (stance.length) {
        html += P.section("Stance", P.listBlock("", stance));
      }
      return html;
    },
    pack(items, state) {
      const q = quorum(state);
      const d = desk(state);
      const ledger = q.ledger || [];
      // U3: say "Ledger" in-panel so players find facts without relying on rail chrome alone.
      const label = d.ledger_label || "Ledger";
      const head = ledger.length
        ? `${label} · ${countPhrase(ledger.length, "fact", "facts")}`
        : label;
      let html = ledger.length
        ? P.section(head, P.listBlock("", ledger.map((f) =>
          `${f.id}: ${f.text}${f.source ? ` (${f.source})` : ""}`)))
        : P.section(label, `<p class="empty-line">No citable facts yet.</p>`);
      const list = items || [];
      if (list.length) {
        html += P.section("Hooks / gear", P.packCards(list));
      } else if (!ledger.length) {
        const retrieve = ((q.offers || []).find((row) => row && row.op === "reveal_fact") || {}).id
          || "retrieve";
        html += `<p class="empty-line">${P.esc(retrieve)} from the cache to grow the Ledger.</p>`;
      }
      return html;
    },
    hands(state) {
      const pc = ((state || {}).pc) || {};
      const sys = ((state || {}).system) || {};
      const q = quorum(state);
      const label = (sys.labels && sys.labels.hands) || "Attention";
      const attn = Number(pc.attention ?? 0);
      const refresh = Number(pc.refresh_attention ?? attn) || 3;
      let body = P.track(label, attn, refresh, "mind");
      body += P.listBlock("", [
        `Pulse ${q.pulse != null ? q.pulse : "—"}`,
        `Ticks left ${q.ticks != null ? q.ticks : "—"}`,
        `Drift ${q.drift != null ? q.drift : "—"} / ${q.max_drift != null ? q.max_drift : "—"}`,
        `Digest ${q.digest || "—"}`,
        `Cache left ${q.cache_remaining != null ? q.cache_remaining : "—"}`,
      ]);
      return P.section(label, body);
    },
    play(state, parts) {
      const q = quorum(state);
      const d = desk(state);
      const frame = q.frame || [];
      const seals = q.seals || {};
      const sealLines = Object.keys(seals).length
        ? Object.entries(seals).map(([who, dig]) => `${who} → ${dig}`)
        : ["No Seals yet"];
      // U3: RHSP word is "Frame" (Play rail) — keep Beacon as fiction, not the find label.
      const frameLabel = d.frame_label || "Frame";
      const frameHead = frame.length
        ? `${frameLabel} · ${countPhrase(frame.length, "warrant", "warrants")}`
        : frameLabel;
      const moveId = (op, fallback) => {
        const offer = (q.offers || []).find((row) => row && row.op === op);
        return (offer && offer.id) || fallback;
      };
      const insert = moveId("insert_warrant", "propose");
      const cite = moveId("add_cites", "cite");
      const challenge = moveId("open_challenge", "challenge");
      const revise = moveId("amend_warrant", "revise");
      const retrieve = moveId("reveal_fact", "retrieve");
      const seal = moveId("seal_frame", "seal");
      const wait = moveId("wait", "pass");
      let block = P.section(
        frameHead,
        frame.length
          ? P.listBlock("", frame.map(warrantLine))
          : `<p class="empty-line">Frame blank — ${P.esc(insert)} a warrant.</p>`,
      );
      block += P.section("Seals", P.listBlock("", sealLines));
      if ((q.challenges || []).length) {
        block += P.section(
          "Open challenges",
          P.listBlock("", q.challenges.map((c) =>
            `${c.warrant} (by ${c.by}, due pulse ${c.due_pulse})`)),
        );
      }
      if (q.locked) {
        block += P.section("Status", `<p class="empty-line">Frame locked.</p>`);
      } else if (q.failed) {
        block += P.section("Status", `<p class="empty-line">${P.esc(q.fail_reason || "Failed.")}</p>`);
      }
      const ended = !!(q.locked || q.failed || (state && state.status === "won")
        || (state && state.status === "lost"));
      if (!ended) {
        const cacheLeft = Number(q.cache_remaining);
        const canRetrieve = !Number.isFinite(cacheLeft) || cacheLeft > 0;
        const firstWarrant = frame[0] && frame[0].id;
        const label = (id) => id ? id.charAt(0).toUpperCase() + id.slice(1) : id;
        const chips = [
          // Fiction-heavy moves stay as suggest lines.
          P.chip(label(insert), `I ${insert} a warrant on the Frame with cites from the Ledger`),
          firstWarrant
            ? P.chip(label(challenge), `I ${challenge} warrant ${firstWarrant}`, {
              hint: firstWarrant,
              act: { type: challenge, warrant: firstWarrant },
            })
            : P.chip(label(challenge), `I ${challenge} a warrant on the Frame`),
          P.chip(label(cite), `I ${cite} Ledger facts onto a warrant`),
          firstWarrant
            ? P.chip(label(revise), `I ${revise} warrant ${firstWarrant}`, {
              hint: firstWarrant,
            })
            : P.chip(label(revise), `I ${revise} a warrant on the Frame`),
          P.chip(label(retrieve), `I ${retrieve} from the cache into the Ledger`, {
            hint: canRetrieve ? "d6 vs opacity" : "Cache empty",
            disabled: !canRetrieve,
            act: canRetrieve ? { type: retrieve } : undefined,
          }),
          P.chip(label(seal), `I ${seal} the current Frame digest`, {
            hint: frame.length ? "Lock digest" : "Frame empty",
            disabled: !frame.length,
            act: frame.length ? { type: seal } : undefined,
          }),
          P.chip(label(wait), `I ${wait} this Pulse`, {
            act: { type: wait },
          }),
        ];
        block += `<div class="seen"><div class="who">Protocol moves</div>${P.playsBlock(chips)}</div>`;
      }
      return P.appendPlays(parts, block, "before");
    },
  });
})();
