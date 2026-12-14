// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// Renders the boards of data.js into the pages. It shows no run result: a
// board line names the board and where its record is. Markup hooks:
//   <tbody data-summary="boards"> one row per board (status.html)
//   <tbody data-status="board">   the record line of one board (status.html)
(function () {
  "use strict";
  var D = window.YAKOGL_DATA;
  if (!D) return;
  document.documentElement.classList.add("has-data");

  function esc(s) {
    return String(s).replace(/[&<>"]/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c];
    });
  }
  function recordLink(b) {
    return '<a href="' + esc(D.repo + "/tree/main/" + b.record) + '">' + esc(b.record) + "</a>";
  }
  function support(b) {
    return b.support === "wip" ? "WIP" : "Supported";
  }

  // status.html: one row per board.
  var sums = document.querySelectorAll('tbody[data-summary="boards"]');
  for (var s = 0; s < sums.length; s++) {
    var rows = "";
    for (var i = 0; i < D.boards.length; i++) {
      var b = D.boards[i];
      rows += '<tr><th scope="row"><a href="' + esc(b.url) + '">' + esc(b.name) + "</a></th><td>" +
        esc(b.soc) + "</td><td>" + esc(b.gpu) + "</td><td>" + esc(b.storage || "") + "</td><td>" +
        support(b) + (b.note ? '<div class="fnote">' + esc(b.note) + "</div>" : "") +
        "</td><td>" + recordLink(b) + '<div class="prov"><code>' + esc(b.state) + "</code></div></td></tr>";
    }
    sums[s].innerHTML = rows;
  }

  // status.html: the record line of one board.
  var tbodies = document.querySelectorAll("tbody[data-status]");
  for (var t = 0; t < tbodies.length; t++) {
    var id = tbodies[t].getAttribute("data-status"), html = "";
    for (var j = 0; j < D.boards.length; j++) {
      var bd = D.boards[j];
      if (bd.id !== id) continue;
      html = '<tr><th scope="row">Record</th><td>' + recordLink(bd) +
        '</td><td>State: <code>' + esc(bd.state) + "</code></td></tr>";
    }
    tbodies[t].innerHTML = html;
  }
})();
