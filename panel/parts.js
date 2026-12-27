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

// What goes to the clipboard: without the marks of safe(), and with the line
// ends of a file instead of those Qt has inside a text.
function plain(text) {
    return text.replace(/\u200b/g, "").replace(/[\u2028\u2029]/g, "\n").replace(/\u00a0/g, " ");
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

// Where an AI can come from. With "keys" it is a company, and that is where
// the person gets a key; without, a program on this computer.
var places = [
    { name: "OpenRouter", address: "https://openrouter.ai/api/v1", keys: "https://openrouter.ai/settings/keys", about: "Many AIs with one key. Models marked Free cost nothing." },
    { name: "Google Gemini", address: "https://generativelanguage.googleapis.com/v1beta/openai", keys: "https://aistudio.google.com/apikey", about: "Google may let you use some models free, up to a limit." },
    { name: "Groq", address: "https://api.groq.com/openai/v1", keys: "https://console.groq.com/keys", about: "Very quick answers from open models." },
    { name: "Mistral", address: "https://api.mistral.ai/v1", keys: "https://console.mistral.ai/api-keys", about: "" },
    { name: "DeepSeek", address: "https://api.deepseek.com/v1", keys: "https://platform.deepseek.com/api_keys", about: "Needs credit there." },
    { name: "OpenAI", address: "https://api.openai.com/v1", keys: "https://platform.openai.com/api-keys", about: "Needs credit there. A ChatGPT plan is not part of it: use Codex for that." },
    { name: "Claude API", address: "https://api.anthropic.com/v1", keys: "https://platform.claude.com/keys/api-keys", about: "Needs credit there. A Claude plan is not part of it: use Claude Code for that." },
    { name: "LM Studio", address: "http://127.0.0.1:1234/v1", about: "Load a model in LM Studio and start its server in the Developer tab." },
    { name: "llama.cpp", address: "http://127.0.0.1:8080/v1", about: "Start it first: llama-server -m model.gguf" },
    { name: "Other", address: "", about: "Any AI that understands the OpenAI API. Leave the key empty if it needs none." }
];
