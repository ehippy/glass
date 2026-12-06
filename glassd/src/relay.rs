//! Messages for other agents, the part that doesn't need the model.
//!
//! "Ask Hermes for a status report", "tell codex…" and "what did Hermes say?" are read here.
//! Every send goes to Hermes, who passes messages for other agents on; replies are spoken in
//! their own words, so she can't invent an answer. Anything this can't read with confidence
//! (an unknown name, an ambiguous sentence) falls through to the rules and the model, which
//! send through the `hermes` tool.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::mqtt::RelayReply;

/// Tells the page a message is on its way to `agent` (`phase` "sending"), how it went
/// ("delivered", "failed"), or that a reply is coming in ("reply").
pub fn show(hub: &crate::hub::Hub, agent: &str, phase: &str) {
    hub.send(json!({"t": "relay", "agent": agent, "phase": phase}));
}

/// How she says an agent's reply: its own text, verbatim.
pub fn announce(from: &str, text: &str, error: bool) -> String {
    let name = display_name(from);
    if error { format!("{name} reported a problem: {text}") } else { format!("{name} says: {text}") }
}

/// "hermes" -> "Hermes" for speech.
pub fn display_name(agent: &str) -> String {
    let mut c = agent.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// Send this agent the utterance.
    Send(String),
    /// Report this agent's latest reply (or that it's still pending).
    Read(String),
    /// "Ask him ..." with nobody to be "him".
    Clarify,
}

/// Agents she can address by name (from `[agents]` in glassd.toml), with their other names.
pub struct Directory {
    names: BTreeMap<String, String>,
}

impl Directory {
    pub fn new(agents: &HashMap<String, Vec<String>>) -> Self {
        let mut names = BTreeMap::new();
        for (agent, spoken) in agents {
            let agent = agent.to_lowercase();
            names.insert(agent.clone(), agent.clone());
            for s in spoken {
                names.insert(s.to_lowercase(), agent.clone());
            }
        }
        Self { names }
    }

    /// The first agent named in what was said.
    pub fn find(&self, said: &[String]) -> Option<String> {
        said.iter().find_map(|w| self.names.get(w).cloned())
    }
}

const SEND_VERBS: [&str; 7] = ["ask", "asked", "tell", "message", "send", "ping", "text"];
const READ_WORDS: [&str; 11] =
    ["reply", "replies", "replied", "answer", "answered", "said", "says", "say", "messages", "back", "respond"];
const PRONOUNS: [&str; 9] = ["he", "him", "he's", "she", "her", "she's", "they", "them", "they're"];
/// How long "him"/"her" keeps meaning the last agent; after that it's more likely a person.
const REFERENT_FRESH: Duration = Duration::from_secs(180);
const NEGATIONS: [&str; 5] = ["don't", "dont", "never", "stop", "not"];
/// Openings that talk about messaging rather than ask for it: "why didn't you ask", "did you tell".
const ABOUT: [&str; 6] = ["why", "did", "have", "has", "were", "was"];

/// Reads a request that's about messaging an agent. `referent` is who "him"/"her" means: the last
/// agent mentioned, messaged or heard from. None = not clearly a messaging request.
pub fn intent(said: &[String], dir: &Directory, referent: Option<&str>) -> Option<Intent> {
    let has = |w: &str| said.iter().any(|s| s == w);
    let joined = said.join(" ");
    let named = dir.find(said);
    let pronoun = PRONOUNS.iter().any(|p| has(p));
    let target = named.clone().or_else(|| if pronoun { referent.map(str::to_owned) } else { None });

    // drop politeness so "can you please ask..." reads like "ask..."
    let mut rest: &[String] = said;
    while let Some((first, tail)) = rest.split_first() {
        if ["hey", "please", "can", "could", "would", "will", "you", "i", "want", "to", "ok", "okay", "so"]
            .contains(&first.as_str())
        {
            rest = tail;
        } else {
            break;
        }
    }
    let opener = rest.first().map(String::as_str).unwrap_or("");
    let self_directed =
        matches!(rest.get(1).map(String::as_str), Some("me" | "us")) && matches!(opener, "tell" | "ask" | "send");
    // "Hermes said to ...": reporting the agent's words, not asking to send
    let reported = named.as_ref().is_some_and(|n| {
        said.windows(2)
            .any(|w| dir.names.get(&w[0]) == Some(n) && matches!(w[1].as_str(), "said" | "says" | "told" | "wants"))
    });
    let negated = NEGATIONS.iter().any(|n| has(n)) || joined.contains("do not");
    let send_verb = SEND_VERBS.iter().any(|v| has(v)) || joined.contains("reach out");

    if send_verb && !negated && !self_directed && !reported && !ABOUT.contains(&opener) {
        return match target {
            Some(t) => Some(Intent::Send(t)),
            // "ask him ..." means an agent: ask which. "them"/"they" with no agent in mind is people
            // ("a message from me to them": a note for the kids), so the model handles that
            None if pronoun
                && (referent.is_some() || ["he", "him", "he's", "she", "her", "she's"].iter().any(|p| has(p))) =>
            {
                Some(Intent::Clarify)
            }
            None => None, // an unknown name or no recipient: the model can ask or check presence
        };
    }
    let asking_about_reply =
        READ_WORDS.iter().any(|w| has(w)) || joined.contains("hear from") || joined.contains("heard from");
    if asking_about_reply && !send_verb {
        return target.map(Intent::Read);
    }
    if asking_about_reply && self_directed {
        // "tell me what Hermes said"
        return target.map(Intent::Read);
    }
    None
}

/// Who she's been talking to: the referent for "him"/"her" and each agent's latest reply
/// as received.
#[derive(Default)]
pub struct Conversations {
    referent: Option<(String, Instant)>,
    answers: BTreeMap<String, (String, bool)>,
}

impl Conversations {
    /// Who "him"/"her" means, while the conversation with that agent is recent.
    pub fn referent(&self) -> Option<&str> {
        self.referent.as_ref().filter(|(_, at)| at.elapsed() < REFERENT_FRESH).map(|(a, _)| a.as_str())
    }

    /// An agent was named, even in passing: it's who "him" means next.
    pub fn mentioned(&mut self, agent: &str) {
        self.referent = Some((agent.to_string(), Instant::now()));
    }

    pub fn replied(&mut self, reply: &RelayReply) {
        self.mentioned(&reply.from);
        self.answers.insert(reply.from.clone(), (reply.text.clone(), reply.error));
    }

    /// The answer to "what did they say?", from received text only.
    pub fn status(&self, agent: &str) -> String {
        let name = display_name(agent);
        match self.answers.get(agent) {
            Some((text, error)) => announce(agent, text, *error),
            None => format!("I haven't heard anything back from {name}."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    fn dir() -> Directory {
        Directory::new(&HashMap::from([
            ("hermes".to_string(), vec!["hermys".to_string(), "hermy".to_string()]),
            ("codex".to_string(), vec![]),
        ]))
    }

    #[test]
    fn sends_to_named_agents_and_the_current_referent() {
        let d = dir();
        for text in [
            "ask Hermes for a status report",
            "reach out to Hermes right now",
            "Ask him what Nintendo games we worked on today",
            "I want you to send a hello to Hermes please",
            "what do you miss your whatever tell fucking Hermes about it",
            "I'm trying to get you to message Hermes anything at all",
            "Ask her for a pingback please",
            "asked Hermes what he's working on",
            "can you ping hermy",
            "tell hermys the build is green",
        ] {
            assert_eq!(intent(&said(text), &d, Some("hermes")), Some(Intent::Send("hermes".into())), "{text}");
        }
        assert_eq!(intent(&said("tell codex to rebase"), &d, None), Some(Intent::Send("codex".into())));
    }

    #[test]
    fn reads_replies_from_received_text() {
        let d = dir();
        for text in [
            "are you getting messages from Hermes",
            "tell me what Hermes said",
            "what did he say",
            "did you hear from Hermes",
            "has hermy replied",
        ] {
            assert_eq!(intent(&said(text), &d, Some("hermes")), Some(Intent::Read("hermes".into())), "{text}");
        }
    }

    #[test]
    fn leaves_everything_else_to_the_rules_and_model() {
        let d = dir();
        for text in [
            "why didn't you ask Hermes",
            "don't send anything to Hermes",
            "Hermes said to send him another message",
            "remember I call Hermes hermy",
            "set a timer",
            "tell me a joke",
            "can you ask what time it is",
            "tell everyone goodnight",
            "ask me something",
            "did you tell Hermes",
        ] {
            assert!(!matches!(intent(&said(text), &d, Some("hermes")), Some(Intent::Send(_))), "{text}");
        }
        assert_eq!(intent(&said("tell me a joke"), &d, Some("hermes")), None);
        assert_eq!(intent(&said("ask what time it is"), &d, None), None);
        // with no agent in mind, "them" is people: a note for the kids, not "which agent?"
        for text in ["a message from me to them", "leave them a message that dinner is at six"] {
            assert_eq!(intent(&said(text), &d, None), None, "{text}");
        }
        assert_eq!(intent(&said("ask him about that"), &d, None), Some(Intent::Clarify));
        assert_eq!(intent(&said("tell the mirror hi"), &d, None), None, "she isn't her own recipient");
    }

    #[test]
    fn conversations_keep_the_latest_reply() {
        let mut c = Conversations::default();
        assert_eq!(c.status("hermes"), "I haven't heard anything back from Hermes.");
        let reply = |text: &str| RelayReply {
            id: "x".into(),
            from: "hermes".into(),
            text: text.into(),
            request: "r1".into(),
            error: false,
            announce: true,
        };
        c.replied(&reply("All green."));
        assert_eq!(c.referent(), Some("hermes"));
        assert_eq!(c.status("hermes"), "Hermes says: All green.");
    }
}
