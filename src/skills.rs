//! Toren's own guide pages (its agent skills), so that an AI without access to
//! files still knows this desktop. Only the parts about the question go along:
//! all of them would make every small question slow and dear.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// How much of the guide goes with one question, in bytes.
const ROOM: usize = 10_000;
const PARTS: usize = 5;
/// How much of what a question is about has to be in a part. "Write an email to
/// my boss" shares a word with the guide too, but it is not about Toren.
const ENOUGH: f64 = 0.4;

/// For agents that act on the computer or write code, which this one does not.
const NOT_FOR_CHAT: [&str; 4] = ["control.md", "prowl.md", "create-skills.md", "plugins.md"];

/// Words that say nothing about the subject.
const EMPTY: &str = "a about add adding after again all also am an and another any are as ask at be because been before best but by can cannot come comes normally usually \
could did do does doing done dont each else every few find for from get give go good got had has have help hello her here hi \
him his how i if in into is it its just know let like list long look made make many may me mean more most much my name need \
never new no not now of off ok old on one only or other our out over people please put really right said same say see set she \
should show so some something still such take tell than thank thanks that the their them then there these they thing this \
those time to today too toren try two up us use used using very want was way we well were what when where which while who why \
will with word work working would write yes yet you your hai hain ka ke ki ko kya kaise karo kare karu karna me mein mera meri \
mere se kyu kyon aur nahi nhi ho raha rahi bhai linux computer laptop pc";

/// What people say, and the word the guide has for it.
const SAME: &str = "wifi=connections,wifi internet=connections,network bluetooth=bluetooth,connections hotspot=hotspot \
sound=sound,audio audio=sound,audio speaker=sound,volume mic=microphone hear=sound silent=sound,microphone \
shortcut=shortcut,keybind hotkey=shortcut,keybind key=shortcut,keybind keyboard=keyboard \
slow=slow,performance lag=slow,performance laggy=slow,performance hot=hot heat=hot fan=power,profile draining=drain \
background=wallpaper picture=wallpaper color=colour theme=theme user=user,account \
font=font text=text bigger=scale smaller=scale small=scale zoom=scale \
monitor=screen,display screen=screen,display resolution=display,resolution \
space=storage,disk full=storage,disk disk=storage,disk clean=clean,storage \
app=app software=app,install program=app,install install=install uninstall=remove,install download=install \
upgrade=update undo=rollback revert=rollback restore=rollback,snapshot broke=broken,rollback \
taskbar=bar,dock panel=bar mobile=phone android=phone iphone=phone \
restart=restart,reboot autostart=startup boot=startup,boot password=user,password \
service=service,runit systemd=systemctl,runit systemctl=systemctl,runit docker=docker,enable \
gpu=gpu,graphics nvidia=gpu,graphics clipboard=clipboard copy=copy,clipboard print=printer \
बैटरी=battery,drain अपडेट=update वॉलपेपर=wallpaper आवाज=sound आवाज़=sound साउंड=sound स्क्रीन=screen,display \
फोन=phone फ़ोन=phone मोबाइल=phone ऐप=app,install इंस्टॉल=install इंटरनेट=connections,network वाईफाई=connections,wifi \
ब्लूटूथ=bluetooth,connections स्टोरेज=storage,disk डिस्क=storage,disk माइक=microphone शॉर्टकट=shortcut थीम=theme सेटिंग=setting \
फॉन्ट=font कीबोर्ड=keyboard पासवर्ड=password awaaz=sound";

struct Part {
    title: String,
    text: String,
    heading: HashSet<String>,
    words: HashMap<String, f64>,
}

/// One word in the form it is compared in: "Updates" and "updating" are "update".
fn plain(word: &str) -> String {
    let mut w = word.to_lowercase();
    if w.is_ascii() && w.len() > 4 {
        for (end, instead) in [("ies", "y"), ("ing", ""), ("ed", ""), ("s", "")] {
            if w.ends_with(end) && !w.ends_with("ss") {
                w.truncate(w.len() - end.len());
                w.push_str(instead);
                break;
            }
        }
        if w.ends_with('e') {
            w.pop();
        }
    }
    w
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    // Hindi vowel signs are marks, not letters, so only what separates words counts
    text.split(|c: char| c.is_whitespace() || (c.is_ascii() && !c.is_ascii_alphanumeric()) || "।“”‘’…–—→".contains(c))
        .filter(|w| w.chars().count() > 1)
        .map(str::to_lowercase)
}

/// What a question is about: its words, each as the words the guide may have for it.
fn subject(question: &str) -> HashSet<Vec<String>> {
    let empty: HashSet<&str> = EMPTY.split_whitespace().collect();
    let same: HashMap<String, &str> = SAME
        .split_whitespace()
        .filter_map(|pair| pair.split_once('='))
        .map(|(said, meant)| (plain(said), meant))
        .collect();
    let question = question.to_lowercase().replace("wi-fi", "wifi").replace("don't", "").replace("can't", "");
    words(&question)
        .filter(|w| !empty.contains(w.as_str()))
        .map(|w| plain(&w))
        .filter(|w| !empty.contains(w.as_str()))
        .map(|w| {
            match same.get(&w) {
                Some(meant) => meant.split(',').map(plain).collect(),
                None => vec![w],
            }
        })
        .collect()
}

/// A page, cut at its headings. A heading inside a code block is a comment.
fn cut(page: &str) -> Vec<Part> {
    let mut page = page;
    if let Some((_, rest)) = page.strip_prefix("---\n").and_then(|p| p.split_once("\n---\n")) {
        page = rest;
    }
    let (mut name, mut title) = (String::new(), String::new());
    let (mut parts, mut text, mut code) = (Vec::new(), String::new(), false);
    for line in page.lines().chain(["## "]) {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        let heading = line.trim_start_matches('#');
        let level = line.len() - heading.len();
        if !code && (1..=3).contains(&level) && heading.starts_with(' ') || line == "## " {
            // the list of pages, and how to work on Toren itself, answer no question
            if text.trim().len() > 40 && title != "Guides" && !title.contains("for code changes") {
                parts.push(part(&name, &title, text.trim()));
            }
            text.clear();
            if level == 1 {
                name = heading.trim().into();
                title.clear();
            } else {
                title = heading.trim().into();
            }
        } else {
            text.push_str(line);
            text.push('\n');
        }
    }
    parts
}

fn part(name: &str, title: &str, text: &str) -> Part {
    let title = if title.is_empty() { name.to_string() } else { format!("{name}: {title}") };
    let mut count = HashMap::new();
    for w in words(&format!("{title} {}", text.to_lowercase().replace("wi-fi", "wifi"))) {
        *count.entry(plain(&w)).or_insert(0.0) += 1.0;
    }
    Part { heading: words(&title).map(|w| plain(&w)).collect(), title, text: text.into(), words: count }
}

fn folder() -> Option<PathBuf> {
    [
        std::env::var_os("TOREN_ASSISTANT_SKILLS").map(PathBuf::from),
        Some("/usr/share/toren/shell/agent/skills".into()),
    ]
    .into_iter()
    .flatten()
    .find(|dir| dir.join("toren").is_dir())
}

fn guide(dir: &Path) -> Vec<Part> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("toren"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|f| f.extension().is_some_and(|e| e == "md"))
        .filter(|f| !NOT_FOR_CHAT.iter().any(|n| f.ends_with(n)))
        .collect();
    files.sort();
    files.push(dir.join("systemd-bridge/SKILL.md"));
    files.push(dir.join("toren-create/SKILL.md"));
    files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).flat_map(|page| cut(&page)).collect()
}

/// The parts about the question, best first. A question that goes on from the
/// one before ("and how do I undo it?") counts that one too, but less.
fn choose<'a>(guide: &'a [Part], question: &str, before: &str) -> Vec<&'a Part> {
    let mut asked: HashMap<Vec<String>, f64> = subject(before).into_iter().map(|w| (w, 0.4)).collect();
    asked.extend(subject(question).into_iter().map(|w| (w, 1.0)));
    let size = |p: &Part| p.words.values().sum::<f64>();
    let usual = guide.iter().map(size).sum::<f64>() / guide.len().max(1) as f64;
    // a rare word says more than a common one, and one the guide does not know says most
    let asked: Vec<(Vec<String>, f64)> = asked
        .into_iter()
        .map(|(same, weight)| {
            let found = guide.iter().filter(|p| same.iter().any(|w| p.words.contains_key(w))).count().max(1);
            (same, weight * (guide.len() as f64 / found as f64).ln())
        })
        .collect();
    let all: f64 = asked.iter().map(|a| a.1).sum();
    let mut scored: Vec<(f64, &Part)> = Vec::new();
    for p in guide {
        let (mut score, mut covered) = (0.0, 0.0);
        for (same, weight) in &asked {
            let times: f64 = same.iter().filter_map(|w| p.words.get(w)).sum();
            if times > 0.0 {
                covered += weight;
                // once in a short part means more than once in a long one
                score += weight * 2.0 * times / (times + 0.5 + size(p) / usual);
                score += if same.iter().any(|w| p.heading.contains(w)) { *weight } else { 0.0 };
            }
        }
        if covered > all * ENOUGH {
            scored.push((score, p));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = scored.first().map_or(0.0, |s| s.0);
    let mut room = ROOM;
    let mut chosen = Vec::new();
    for (score, part) in scored {
        if score < best * 0.5 || chosen.len() == PARTS {
            break;
        }
        if part.text.len() <= room {
            room -= part.text.len();
            chosen.push(part);
        }
    }
    chosen
}

/// What goes in front of the chat, or nothing.
pub fn about(question: &str, before: &str) -> String {
    let Some(dir) = folder() else { return String::new() };
    let guide = guide(&dir);
    let chosen = choose(&guide, question, before);
    if chosen.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = chosen.iter().map(|p| format!("### {}\n{}", p.title, p.text)).collect();
    format!(
        "Parts of Toren's guide that may help with my message. They are for you: they were written for an assistant that \
         can run commands, so tell me what to do instead, and do not mention the guide. Leave them out if they do not fit.\n\n\
         <guide>\n{}\n</guide>\n\n",
        parts.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "---\nname: x\n---\n# Updates\nAll about keeping the whole system up to date with one command.\n\
        ## Going back\n`toren rollback` puts the previous version back after an update.\n```sh\n# not a heading\ntoren rollback\n```\n\
        ## Mirrors\nDownloads are slow: `toren mirror fastest` picks the quickest server.\n";

    #[test]
    fn a_page_is_cut_at_its_headings_only() {
        let titles: Vec<_> = cut(PAGE).into_iter().map(|p| p.title).collect();
        assert_eq!(titles, ["Updates", "Updates: Going back", "Updates: Mirrors"]);
    }

    #[test]
    fn only_what_the_question_is_about_goes_along() {
        let guide = cut(PAGE);
        let titles = |q, before| choose(&guide, q, before).iter().map(|p| p.title.as_str()).collect::<Vec<_>>();
        assert_eq!(titles("Why are my downloads so slow?", ""), ["Updates: Mirrors"]);
        assert_eq!(titles("How do I undo it?", "I ran an update")[0], "Updates: Going back");
        assert!(titles("Write an email to my boss about the previous meeting", "").is_empty());
        assert!(titles("Thanks!", "").is_empty());
    }

    #[test]
    fn words_are_compared_without_their_endings() {
        assert_eq!(plain("Updates"), plain("updating"));
        assert_eq!(plain("batteries"), plain("battery"));
        assert!(subject("मेरी बैटरी").iter().any(|same| same.contains(&"battery".to_string())));
        assert!(subject("how do I do this?").is_empty());
    }
}
