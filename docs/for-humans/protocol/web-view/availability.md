# availability

The commands that cannot run now, and why. Each
[web view](../../../../GLOSSARY.md#web-monitor) is told its own, for the
session that it selected. See the [shared rules](README.md), the
[glossary](../../../../GLOSSARY.md) and the [technical terms](../TERMS.md).

**Status: implemented
([#1391](https://github.com/jackgeek/climon2/issues/1391)).**

## The web monitor sends

Once after [`hello`](hello.md), and again whenever a field changes. It is one
text message that holds a [JSON](../TERMS.md#json) object with exactly these
fields:

| Field | Type | Meaning |
|---|---|---|
| `type` | text | `availability` |
| `commands` | list | Each command that cannot run now, in the order of [`bindings`](bindings.md). |

Each has exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `id` | text | The command's ID, as `bindings` has it. |
| `reason` | text | Why it cannot run, in words for the user. |

## Rules

- Each message holds the whole list and replaces the one before it. A command
  that is not in it can run, as far as the web monitor knows.
- The web monitor judges the commands by the web view's selected session and
  how that session stands in this web view. Two web views that selected one
  session can be told different things: only the one that lost the session
  can take control.
- It does not count what the page alone knows, such as an open panel, a text
  selection or a highlighted row or relay. The commands that need one of
  those are listed as if there were none. The page judges them itself.
- `exit` and `chrome.toggle` are always in it. A user leaves a web view by
  closing its page, and a web view has no chrome to turn off.
- A web view does not run a command that is listed, and its key is not typed.
- The message grants nothing. The web monitor judges every request again when
  it arrives.
- It has no answer.

## Example

A web view that selected no session, and then lost one to another web view:

```text
<- {"type":"availability","commands":[
    {"id":"session.delete","reason":"No session selected"},…,
    {"id":"exit","reason":"Close the page to leave: the web monitor goes on"}]}
<- {"type":"availability","commands":[…,
    {"id":"exit","reason":"Close the page to leave: the web monitor goes on"}]}
```
