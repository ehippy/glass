# Changelog

What's new on the glass, newest day first. The binary bakes this file in and she reads it
aloud on "what's new" — so keep lines short and speakable: full sentences without a
trailing period, no abbreviations (the voice reads every word as written), nothing that
only makes sense on GitHub.

The convention: whoever ships a change to the mirror adds or extends a bullet for it in
the same pull request, under the day it goes live (or a new `## 2026-12-30

- The art gallery picks its paintings out of the museum's whole collection listing instead of a search that stops answering after twenty pages, so "start an art slideshow" opens the gallery instead of reporting that the museum didn't answer

## YYYY-MM-DD` heading if
it's the first change that day). Internal work (CI, gates, refactors) gets a bullet only
when it changes something he can notice or ask about.

## 2026-12-29

- You can say play some music on the Sonos and she starts your favorites playing, by name or on her own

## 2026-12-28

- Art gallery mode: say "art gallery mode" or "start an art slideshow" and the glass fills with public-domain paintings from the Art Institute of Chicago, a new one about every forty-five seconds, endlessly. It never drifts back to the ambient screen on its own — it keeps going until you say "stop the slideshow" or dismiss

## 2026-12-27

- A follow-up that answers with just ok is taken as an answer, so one probe costs one request
- The mirror no longer counts a widget hidden behind a picture as visible
- Countdowns to Thanksgiving, Christmas, Halloween and New Year’s Day now use the local calendar
- You can say gestures are off and ask the mirror to turn them back on in the same breath

- The mirror only takes "that's all" and "never mind" as sleep commands when you say them on their own

## 2026-12-15

- A phone's last picture no longer stays stuck on the glass after you stop mirroring
- The code for casting from a phone fills the whole glass in big numbers, whatever widgets are showing, and the glass goes dark again by itself when the casting is over
- The screen stays dark while she's off: restarting the mirror, or ending a cast or a video, no longer leaves it glowing black
- Casting from a phone lets you in now: a mistyped code can be tried again, where before one typo locked the phone out
- The mirror remembers a phone once it has paired, so it only asks for the code the first time, and "forget Ana's phone" really does forget it
- The glass comes back by itself when you stop mirroring, and playing music from a phone no longer turns the screen sideways
- A mirrored phone is drawn at the full height of the glass, so it's much sharper

## 2026-12-14

- The mirror can take a cast: say "stop casting" and whoever is mirroring their phone gets the glass back, say "who's casting" to hear who, say "what's the pairing code" to have the glass read it out, and say "forget Ana's phone" to un-pair a device
- The first cast from a device puts a four-digit code on the glass to type into the phone, once per device, ever; a stranger on the network gets nothing
- A phone's screen, a video handed over, or its music covers the glass like a show does, so she knows the glass is covered even though the page can't see it, and the clock and widgets come back the moment the sender leaves
- A cast is right side up: the panel turn that video and web pages already needed is now written down once, in `[display] turn`, and every cover that needs the panel turned gets the same pair of commands from it
- Casting is off until a mirror asks for it: `tools/glass-cast.sh --install` puts the listener on the Pi and opens the ports a sender needs, and `[cast] enabled = true` turns it on

## 2026-12-12

- The glass can rotate through your widgets: say "rotate through the widgets" and every widget takes the whole screen in turn until you close it
- Agents can put a picture on a note now: Claude can show you a screenshot of what it just built, beside its words on the shelf and above them in "show my notes"
- Agents can send a photo gallery: one picture at a time across the shelf, drifting slowly and fading into the next, with its caption under it, and full screen when you ask for it
- Pictures from agents have no frame on the glass: their edges fade into the dark

## 2026-12-11
- The small marks in the corner widgets are sharp again: a health sparkline is a thin line, not a bar of glow
- Widget content now stays inside its own box: a long to-do list pages its overflow instead of writing across the widget beneath it

## 2026-12-10
- The ink is right on the big panel again: the clock, the date and every reading come up solid instead of a faint dusting
- The seven-day forecast shows its weather picture beside each day again, instead of piling all seven into one blob in the middle of the glass
- A forecast hour whose picture is unknown loses only that picture, not the whole forecast

## 2026-12-08
- Her picture deck is gone: she no longer draws pictures of herself or runs the picture slideshow
- The outfits feature is gone: she no longer suggests what to wear or keeps a wardrobe

## 2026-12-07
- A scene with a widget in the middle, like the technical one, no longer has the clock showing through it
- Full-screen web sites now come up turned for the glass: "show me the Times" reads upright, the way videos already did, and the panel straightens itself back when the page closes
- A full-screen web page now survives a cold start: even when the mirror has just booted and its desktop compatibility layer is not up yet, the page opens on the display server the glass actually runs
- Full-screen sites are no longer recolored: one with its own dark look still uses it, and the rest, like the Times, show as designed
- She is much less likely to say a command worked when nothing happened: she tries again, or says so
- She knows when a web site covers the glass, and closes it by name or with "close the browser"
- Say "set the volume to forty" and it happens right away
- What she overhears without her name is forgotten when the conversation ends
- "Show my agenda full screen" works
- The glass dresses up for more than Christmas: New Year's, Valentine's Day, Pi Day, May the Fourth, the Fourth of July, Halloween and Thanksgiving each come up on their own days, and New Year's counts down the last minute
- Birthdays in the household's settings get balloons, confetti and the name on the glass
- See any of them early with "show me the Halloween look", then say "holiday mode auto" to go back

## 2026-12-06
- The weather is two widgets with two honest names: a Today's weather corner, and a seven-day forecast — and the forecast board now really shows seven days at rest, Today first, instead of an hours strip

## 2026-12-04
- Say "show what you're doing" and a debug widget shows what she heard, each tool she uses, and what she said, as it happens in small type, so more of it fits
- Asking what she can see now looks through the camera and describes the room
- Ask what to wear and she picks an outfit from the wardrobe to suit the weather
- The glass keeps its own changelog: ask what's new and she reads what changed lately

## 2026-12-03
- The TV no longer shows up as a Sonos source
- Widget rotation deals each sweep in a shuffled order
- Hermes jobs survive restarts and the Hermes widget shows their live progress
