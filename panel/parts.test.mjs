import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";
const c = {};
vm.createContext(c);
vm.runInContext(fs.readFileSync(new URL("parts.js", import.meta.url), "utf8").replace(/^\.pragma.*$/m, ""), c);
const kinds = t => Array.from(c.split(t), p => [p.code, p.text]);

test("text and code are parted, also while the code is being written", () => {
    assert.deepEqual(kinds("Run:\n```sh\nls <a>\n```\nDone"), [[false, "Run:"], [true, "ls <a>"], [false, "Done"]]);
    assert.deepEqual(kinds("Run:\n```sh\nls"), [[false, "Run:"], [true, "ls"]]);
    assert.deepEqual(kinds("````\n```\n````"), [[true, "```"]]);
});
test("no picture and no HTML gets through", () => {
    for (const bad of ["![x](https://a.b/c.png)", "<img src='https://a.b/c.png'>", "![x][y]\n\n[y]: https://a.b/c.png"]) {
        const [part] = c.split(bad);
        assert.ok(!/!\[/.test(part.text) && !/<[a-z]/i.test(part.text), part.text);
    }
});
test("only web links open", () => {
    assert.ok(c.isWeb("https://toren.org/a"));
    for (const bad of ["file:///etc/passwd", "javascript:x", "steam://run/1", "/bin/sh"]) assert.ok(!c.isWeb(bad));
});
test("a search looks in every tool", () => {
    const ais = [{ id: "claude:opus", tool: "Claude Code", name: "Opus", note: "" }, { id: "grok:claude-opus-5", tool: "Grok", name: "Claude Opus 5", note: "" }];
    assert.equal(c.search(ais, "", "Grok").length, 1);
    assert.equal(c.search(ais, " opus claude", "Grok").length, 2);
    assert.equal(c.search(ais, "opus grok", "").length, 1);
});
