---
title: Using the AI assistant
description: Connect an AI provider or local model to ask about your mail, summarize long messages and help you write.
---

AI in LettAi is completely optional. If you don't add a provider, AI stays off and everything else works as usual. Before LettAi sends any mail content to an AI provider for the first time, it asks for your consent, which you can revoke anytime in Settings.

## Step 1: Connect an AI provider

You can connect AI during the last step of the welcome guide, or anytime later from **Settings → Integrations → AI**, the **Connect AI** strip at the bottom of **Now**, or by pressing `Cmd/Ctrl + J`:

1. Pick a popular cloud provider, choose a local **Ollama / LM Studio / Magpie** service, or search the catalog and **Custom** endpoints.
2. For preset cloud providers, just paste your API key (local services need no key) and click **Connect**; expand the customization or advanced section if you need to change the name, base URL, protocol, or add custom HTTP headers.
3. Pick your **Default model**. In the welcome guide or quick setup dialog you can review the disclosure and optionally enable AI translation in one step, or save first and approve consent when you first use AI. In Settings you can also click **Test** to send one short test message (no mail content is sent).

In the provider list, click **Fetch models** (the refresh icon) anytime to fetch and cache the latest API models, or click **Models** to open the provider's model manager. There you can add custom models, customize display names, context windows, max output tokens, tool calling and reasoning support, and test individual models inline. The model picker opens immediately from cached and preset models without blocking on unresponsive APIs.

Under **Models & reasoning**, configure separate models and reasoning levels for **Assistant chat**, **Summaries & writing** (email summaries, Now overview, action items, and writing help), and **Translation**. When a model supports turning reasoning off, summaries/writing and translation request **Off** by default while chat follows the provider default. For custom models whose reasoning capabilities aren't advertised automatically, declare them under the provider's **Models** tab. Your provider can adjust the requested level.

:::tip[Want to keep your mail completely on your own computer?]
Connect a local model service such as **Ollama** or **LM Studio**. No key is required, and your mail never leaves your machine.
:::

## Ask about your mail

With the assistant turned on, you can chat with it to find, organize or draft replies:

- **Where to open it**: type directly in the box at the bottom of **Now**, or click the assistant button at the bottom right of any mail page (`Cmd/Ctrl + J`) to open the side panel. An open email has its own conversation; switching emails or opening Now never mixes them. In **Conversation** view, the question includes every message of that thread already on this computer (not only the one you have selected), and the chat stays with the thread while you move between its messages.
- **Quick suggested questions**: hover over the bottom-right assistant button to see three suggested questions tailored to what is on screen (your list, open email, selection or draft). Click one to ask right away — suggestions are built locally and send nothing until you click.
- **What you can ask**: try "Which emails need a reply today?", "Turn these meeting emails into a to-do list", or "Draft a polite decline to Alex". Emails and drafts the assistant mentions appear as cards you can click to open.
- **Edit and retry**: hover over any chat message to copy it, edit your own message in place, regenerate the last reply, or continue a reply that was stopped.
- **History**: chats stay on your computer. Click the clock icon to revisit or continue past conversations, or turn off saving and clear history in Settings. A conversation that was started while a specific email was open opens that email and continues in the side panel. If the email has been deleted, the conversation opens on its own.

:::note[Safety boundaries]
- Under **Settings → Integrations → AI → Assistant**, choose which mailboxes the assistant is allowed to read, and add custom instructions (such as how to address you) under **Chat & permissions**.
- The assistant **cannot delete mail**. When it wants to send an email, it shows a confirmation card with the recipients, subject, text and attachments by default — nothing goes out until you click **Send**.
:::

## Summarize an email

Open an email and click **AI summary** (the sparkle icon) in the reading toolbar:

1. Pick a style (**Brief**, **Detailed** or **Key points**, which highlights any to-dos) and a language.
2. Click **Summarize**. The summary appears above the message, where you can copy it, regenerate it, collapse it to one line, or click **Ask more** to continue in the assistant panel.
3. Summaries are saved locally, so reopening the email shows the summary right away without sending it again.

If you want mail from a sender to summarize itself whenever you open it, turn that on in the summary panel. Under **Settings → Integrations → AI → Email summaries**, **Summarize emails** is off by default. You can summarize when you open an email (at least 200 characters of text) or when mail arrives. Choosing arrival also turns on **Download message contents automatically**. Turning that download off later switches this back to summarizing when you open an email. Very short messages, Junk, Trash, and mail already in the mailbox are left alone.

## Label new mail automatically

Under **Settings → Integrations → AI → Assistant**, turn on **Label new mail automatically** (off by default). Turning it on also turns on **Download message contents automatically**. If you later turn that download off in Receiving settings, LettAi asks first; confirming also turns automatic labeling off. After a new message's contents are downloaded, the assistant adds matching tags you already created. It does not create tags, and it does not remove tags you added yourself.

It only labels mail that arrives after you turn the switch on. Junk, Trash, and mail that was already in the mailbox are left alone. If the assistant is off, you have not agreed to send mail to the model, or that mailbox is outside the ones the assistant can use, nothing is sent and no tag is added.

## Summarize a day, a week, or a month

Under **Settings → Integrations → AI → Assistant**, turn on **Summarize mail automatically** (off by default). Choose every day, every week, or every month, and a time from 00:00 to 23:59. Weekly runs on Monday. Monthly runs on the 1st. At that time LettAi summarizes the mail from the period and keeps the messages that matter. Open **Summaries**, just below Calendar in the sidebar, to read them later. The latest one appears at the bottom of **Now**, across the full width, with up to three subjects side by side. Turning automatic summaries off hides that item and the summary on Now. If the app was closed, missed summaries from the last two months are filled in while LettAi is idle, newest first and one at a time, so this does not interrupt what you are doing. A period with no mail is saved without sending anything to the model.

## Write and polish with AI

In the compose window, click **AI writing** (the sparkle icon) in the toolbar or press `Cmd/Ctrl + J` in the body:

- **Draft**: type a few notes and let AI turn them into a full email (replies match the language of the message you're answering by default).
- **Rewrite**: select text (or leave nothing selected to use everything you wrote) and choose **Polish**, **More formal**, **Friendlier**, **More concise**, **Expand**, **Translate into…** or your own request.
- **Proofread**: highlights removed and added words clearly so you can check every change.

Results appear in a preview card right below your text and never alter your draft on their own. Click **Accept** when you're happy (one Undo restores your earlier text), or choose **Insert below**, **Try again** or **Discard**. Quoted original messages and pictures are never sent or modified.

<details>
<summary><strong>Use a proxy just for AI</strong></summary>

AI connects directly by default and does not use your mailbox proxies. Open **Advanced** at the bottom of **Settings → Integrations → AI** to configure an AI-only proxy, then enable it per provider. If the proxy fails, requests stop with an error and never quietly connect directly.

</details>
