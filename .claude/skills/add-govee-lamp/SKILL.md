---
name: add-govee-lamp
description: Add or extend LAN-only support for a Govee lamp model in this bridge (scenes, segments, separate part lights, color temperature, app-only modes) by probing the real device together with the person who owns it. Use when a lamp's effects, segments or parts don't work or aren't exposed, or when asked to support a new Govee model without the cloud API.
---

# Adding support for a Govee lamp

The lamp is the only source of truth. Nothing about what a model accepts
is documented, the lamp doesn't answer the packets that matter, and what
other projects list is often a guess. Every packet that ends up in the
code must have been seen to work on the device, by the person who owns
it. Read `docs/PROBING.md` first: it has the method, the rules for a
probe, and the packets that are known.

## 1. Find out what is missing

* Ask what the Govee app offers for the lamp: its parts and how many
  sections each has, what can be switched or colored separately, and
  which modes exist. Ask what already works in Home Assistant.
* Read the startup log of the bridge for the model, and
  `src/lamp_parts.rs`, `src/lamp_painting.rs`, `src/ble.rs`
  (`ScenePrefixRules`) and `src/service/quirks.rs` for what the model
  already has.
* Fetch the scene catalog of the model (see `docs/PROBING.md`) and look
  at how the data of a scene starts; compare with models that work.

## 2. Probe, in rounds

Write one script per round that imports `scripts/lanprobe.py`, modelled
on `scripts/probe-example.py`, outside of the repository or in a
scratch directory. Check it with `--dry-run`, then ask the person to run
it in a terminal while they can see the lamp, and to tell you when they
are done. Read the answers from the file that the run wrote.

* Follow the rules in `docs/PROBING.md`: one change per step, a known
  look before each step, a first step that must work, open questions,
  distinct colors for the layout.
* Keep a round to about 10-20 steps; it takes the person's time.
* Say in the question what was sent, in plain words, so that the answer
  file can be read on its own later.
* A step that did nothing is not a result until it has been repeated:
  packets get lost. Put it into the next round three times.
* Base each round on the answers of the one before, and ask the person
  about anything in their answers that surprises you instead of
  explaining it away.
* Never send packets whose purpose you don't know and that might change
  more than the look of the lamp.

Stop probing a feature when the app's behaviour can be reproduced, or
say plainly that it couldn't be found.

## 3. Write the code

`CLAUDE.md` has the rules of this repository; they apply here as
everywhere.

* Packets: a row in the model's table in `src/lamp_parts.rs`, or a
  function in `src/lamp_painting.rs`, each with a unit test that has the
  bytes the lamp reacted to, and a comment saying on whose device they
  were found. Scene wrapping: `ScenePrefixRules` in `src/ble.rs`.
* Entities: `src/hass_mqtt/` (`lamp_part.rs` for part lights,
  `vibrant.rs` for the colours of a painting, `switch.rs` and
  `number.rs` for single settings, `enumerator.rs` to offer them).
  Prefer what Home Assistant already has, such as a light, a switch, a
  number or an entry in the effect list, over a text field or a new kind
  of control. A new topic goes through
  `src/hass_mqtt/command_routes.rs`.
* New entities for a lamp that nobody else has tried are marked
  "(experimental)" and start disabled, as the part lights do.
* State: the lamp reports only power, brightness and color. Publish what
  was last set, and never guess.
* What the lamp does by itself is part of the model: which light it
  switches off when another comes on, what a command to the whole lamp
  does to its parts. See `plan` and `after_whole_lamp_white` in
  `src/lamp_parts.rs`, and probe the orders, not only single commands.
* Add the model to `docs/FAQ.md`, a new topic to `docs/MQTT_TOPICS.md`,
  and the packets to the table in `docs/PROBING.md`.

## 4. Check, then let the owner test

* The gate in `CLAUDE.md`: `cargo fmt --all`, `cargo test`,
  `cargo clippy --all-targets`. On a small machine a build can exhaust
  the memory; the Test workflow runs on a push to a branch named
  `community-revival` in a fork, which checks the same without building
  locally.
* The owner tests a released image, not a description. Ask before the
  running bridge is replaced. Give the person a short script or list of
  what to try on the real lamp and what should happen, and treat their
  report as the result. What the unit tests show is that the code does
  what was intended; only the lamp shows that the intention was right.

## Reporting

Say what was confirmed on the device and what wasn't, in those words.
The description of a pull request names the model, what was tried on it
and what was seen, what has not run on a lamp, and that the code was
written with the help of an AI model.
