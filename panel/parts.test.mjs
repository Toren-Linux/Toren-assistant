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
test("a limit says what is left and when it is new", () => {
    assert.deepEqual([0, 0.17, 33, 99.5, 100].map(c.left), ["100% left", "99% left", "67% left", "Under 1% left", "Used up"]);
    assert.equal(c.resets({ when: "Dec 27, 5:40pm" }), "New on Dec 27, 5:40pm");
    assert.equal(c.resets({ resets: new Date(2027, 0, 1, 0, 5).getTime() }), "New on Jan 1, 12:05am");
    assert.equal(c.resets({ resets: new Date(2027, 0, 1, 13, 30).toISOString() }), "New on Jan 1, 1:30pm");
    for (const none of [{}, { resets: null }, { resets: "x" }]) assert.equal(c.resets(none), "");
});
test("only programs on this computer go without https", () => {
    for (const p of c.places) assert.ok(p.address === "" || p.address.startsWith(p.keys ? "https://" : "http://127.0.0.1:"), p.name);
    for (const p of c.places) assert.ok(!p.keys || c.isWeb(p.keys));
});
test("what is copied has no hidden marks", () => {
    assert.equal(c.plain(c.safe("a <b> ![x]") + "\u2029next"), "a <b> ![x]\nnext");
});
