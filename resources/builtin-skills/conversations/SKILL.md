---
name: conversations
description: >-
  Explain how conversations are managed and persisted in the Supergravity
  desktop app. Use when asked to inspect, recover, or organize conversation
  history.
disable-slash-command: true
---

# Managing Conversations

This Tauri desktop build does **not** expose the documented
`ConversationService` Connect HTTP API. It does not start a conversation HTTP
listener or set `SUPERGRAVITY_LS_ADDRESS`, `SUPERGRAVITY_CSRF_TOKEN`, or
`SUPERGRAVITY_CONVERSATION_ID`. Do not attempt the old `curl` examples or claim
that these endpoints are available.

Use the conversation list in the app's sidebar to create, select, or delete
conversations. The active conversation is supplied to the agent by the app.

Conversation data is stored under `~/.supergravity/brain/<conversation-id>/`.
`metadata.json` and `transcript.jsonl` may be encrypted with the local brain key;
do not treat them as plain JSON or edit them directly. The app preserves
pre-compaction messages for display while using a compacted message list for
model context.

There is no supported public HTTP or shell API for reading or changing
conversation state in this build. If the user needs a conversation recovered or
organized, use the app UI and be clear about this limitation.
