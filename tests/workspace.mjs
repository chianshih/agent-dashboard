import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import ts from "typescript";

// Pure modules only. Keep this runnable on Node 20 without a test framework.
async function load(name) {
  const source = await readFile(
    new URL("../src/" + name + ".ts", import.meta.url),
    "utf8",
  );
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.ESNext,
    },
  });
  return import(
    "data:text/javascript;base64," + Buffer.from(outputText).toString("base64")
  );
}
const { sessionState } = await load("sessionState");
const hook = ["working", 100, "Read", true];
assert.equal(sessionState("Waiting", hook, undefined, 120), "Working");
assert.equal(sessionState("Permission", hook, undefined, 30200), "Permission");
assert.equal(sessionState("Idle", hook, undefined, 30200), "Idle");
assert.equal(sessionState("Ended", hook, undefined, 120), "Ended");
assert.equal(
  sessionState("Permission", ["idle", 0, "", false], undefined, 120),
  "Permission",
);
assert.equal(
  sessionState("Idle", undefined, { state: "Working", since: 2 }, 120),
  "Completed",
);
assert.equal(
  sessionState("Idle", undefined, { state: "Completed", since: 2 }, 30200),
  "Idle",
);
const { parsePatch } = await load("patch");
const { rows, lines } = parsePatch(
  "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -9,3 +10,2 @@\n hello\n-old\n-gone\n+new\n@@ -40 +50 @@\n+last\ndiff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-b",
  "",
);
assert.equal(rows[5].left.old, 10);
assert.equal(rows[5].right.next, 11);
assert.equal(rows[6].right, undefined);
assert.equal(lines.find((l) => l.raw === "+last").next, 50);
assert.equal(lines.at(-1).file, "b");
assert.equal(lines.at(-1).old, 1);
console.log("Hook freshness, terminal fallback and split diff mapping passed");

const layout = await load("layout");
let tree=layout.divide("a","a","b","stack");
tree=layout.divide(tree,"a","files:a","side");
tree=layout.divide(tree,"b","diff:b","side");
const sizes=layout.geometry(tree);
assert.equal(sizes.panes.size,4);
assert.equal(sizes.bars.length,3);
assert.deepEqual(sizes.panes.get("diff:b"),{top:50,left:50,width:50,height:50});
tree=layout.resize(tree,sizes.bars[1].key,.65);
assert.equal(layout.geometry(tree).panes.get("files:a").left,65);
assert.deepEqual(layout.leaves(layout.keep(tree,key=>layout.owner(key)==="b")),["b","diff:b"]);
assert.deepEqual(layout.restore(JSON.parse(JSON.stringify({"/one":tree,"/broken":{axis:"side"}}))),{"/one":tree});
assert.deepEqual(layout.divide(tree,"b","a","stack"),tree);
console.log("Nested splits, restore, resize and hidden panes passed");
