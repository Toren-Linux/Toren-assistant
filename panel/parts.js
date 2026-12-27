.pragma library

// An answer in the parts it is drawn in: text, and code in a box of its own.
function split(text) {
    var out = [], lines = String(text).split("\n"), now = [], fence = "", lang = "";
    function close(kind) {
        var body = now.join("\n");
        if (kind === "code" || body.trim() !== "")
            out.push(kind === "code" ? { code: true, text: body, lang: lang } : { code: false, text: safe(body.trim()), lang: "" });
        now = [];
    }
    for (var i = 0; i < lines.length; i++) {
        var m = /^\s*(`{3,}|~{3,})\s*([^`\s]*)[^`]*$/.exec(lines[i]);
        if (!fence && m) {
            close("text");
            fence = m[1]; lang = m[2];
        } else if (fence && m && m[2] === "" && m[1][0] === fence[0] && m[1].length >= fence.length) {
            close("code");
            fence = "";
        } else {
            now.push(lines[i]);
        }
    }
    // a box that is still being written shows already
    close(fence ? "code" : "text");
    return out;
}

// Qt draws HTML and loads pictures inside Markdown, from the internet too. An
// answer must not do that: a zero-width space after "<" and "!" undoes both.
function safe(text) {
    return text.replace(/</g, "<\u200b").replace(/!(?=\[)/g, "!\u200b");
}

function isWeb(link) {
    return /^https?:\/\/[^\s]+$/i.test(link);
}

// Whether a model can answer here at all.
function answers(ai) {
    return ai.note !== "Only in OpenCode itself";
}

// The models of one tool, or with words to look for, those of all tools.
function search(ais, words, tool) {
    var wanted = words.toLowerCase().split(/\s+/).filter(function (w) { return w; });
    if (wanted.length === 0) return ais.filter(function (a) { return a.tool === tool; });
    return ais.filter(function (a) {
        var all = (a.id + " " + a.tool + " " + a.name + " " + a.note).toLowerCase();
        return wanted.every(function (w) { return all.indexOf(w) >= 0; });
    });
}

function ago(time, now) {
    var min = Math.floor((now - time) / 60000);
    if (min < 1) return "just now";
    if (min < 60) return min + " min ago";
    if (min < 24 * 60) return Math.floor(min / 60) + " h ago";
    var days = Math.floor(min / 1440);
    return days === 1 ? "yesterday" : days + " days ago";
}

// What is left of a limit. Less than one percent is not nothing.
function left(used) {
    var n = 100 - used;
    return n <= 0 ? "Used up" : n < 1 ? "Under 1% left" : Math.floor(n + 0.01) + "% left";
}

// When a limit is new again: Claude Code says it in words, the others as a time.
function resets(limit) {
    if (limit.when) return "New on " + limit.when;
    var d = limit.resets ? new Date(limit.resets) : null;
    if (!d || isNaN(d)) return "";
    var month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][d.getMonth()];
    var min = d.getMinutes();
    return "New on " + month + " " + d.getDate() + ", " + (d.getHours() % 12 || 12) + ":" + (min < 10 ? "0" : "") + min + (d.getHours() < 12 ? "am" : "pm");
}
