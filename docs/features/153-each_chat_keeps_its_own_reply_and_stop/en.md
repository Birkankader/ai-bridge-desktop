# Each chat keeps its own reply and its own Stop

Two chats can work at the same time, and a chat goes on when you leave it
([128](../128-a_chat_goes_on_when_you_leave_it/en.md)). Two things went wrong when you moved between
them while one was answering:

- **A reply showed up in the wrong chat.** You left a chat that was still answering and opened a
  new, empty chat. The old chat's reply, its queued messages, its error or the end of its turn could
  be drawn in the empty chat.
- **Stop ended the wrong chat.** Pressing Stop there ended the turn of the chat you had left, the
  one that was really running, instead of doing nothing.

Both are fixed. A chat now shows only what belongs to it, and Stop ends only the chat it is pressed
in.

## What you see now

- **An empty new chat stays empty** until you send its first message, whatever another chat is
  doing. The other chat goes on by itself; its row in the sidebar shows that it is working, and
  opening it shows its reply where it is.
- **Stop is for the chat on screen.** In a chat that is answering it ends that answer and its
  waiting messages, as before. In a chat that has nothing running it does nothing. It never reaches
  a chat you are not looking at.
- **The permission mode you pick is for the chat on screen**, also in the moment right after you
  open it.
- **A chat you open while another is sending keeps its live reply.** Sending a message and opening
  another chat at once used to be able to leave the window listening to the chat of the send, so the
  chat on screen got no new text while it ran.
- **A command typed in a new chat goes to that chat.** `/reload-plugins` and `/btw` in a new Claude
  Code chat used to go to the chat that was open before it.

## Under the hood

A window has **one subscription** in the core: the chat whose pushes it receives
(`sessions/live.rs`). Opening a chat (`LOAD_SESSION`) or sending in one (`SEND_MESSAGE`) moves it.
An empty new chat moves nothing, so the window is still subscribed to the chat it showed before, and
for a moment after any navigation the subscription can lag behind the screen. Three places took the
subscription for the chat on screen; none of them does now.

1. **The window checks every push.** Every push of a session's turn carries that session's id on its
   envelope. `hooks/chatStream/ownership.ts` (`ownsPush`) lets a push through only when it belongs to
   the chat on screen, or, in an empty chat, to the chat that chat is starting (the id reserved for
   its first send). It covers the records of the built-in agent (`ENGINE_EVENT`) and, new here, the
   CLI's events, `STREAM_END`, `SERVICE_ERROR`, `USER_MESSAGE_BROADCAST`, `CONTEXT_BUDGET`,
   `API_RECOVERY_STATUS`, `AUTH_ERROR_DIAGNOSIS` and `SEND_RECORDED`. Before, an empty chat only
   kept out the one chat the window had left last, and only its records.
2. **Stop names its chat or does nothing.** `STOP_SESSION` without a `sessionId` used to stop the
   chat the window was subscribed to. The core now stops nothing without a name
   (`handlers/chat.rs::stop_session`), and the window sends no Stop when it has no chat to name.
3. **A request that names its chat is for that chat.** `SET_PERMISSION_MODE` carries the chat's id
   and the core uses it. `SEND_CONTROL_REQUEST` counts the subscription only when it is the chat
   the request names.

The subscription itself is also moved earlier: `SEND_MESSAGE` subscribes the window before it waits
for anything (it used to map the chat's workspace first), so the subscription ends at the chat of the
newest request.

## What is not here

- **No reproduction in the running app.** The cause was found by reading the code and pinned by
  tests: a Stop with no chat named was shown to end the subscribed chat (a core test that failed
  before the fix), and the window tests deliver another chat's pushes to an empty chat and to a chat
  on screen. It was not replayed by hand in an installed build.
- **One window, one subscription** stays as it is. A window does not receive the live records of a
  chat it does not show; the sidebar's "working" and "waiting for you" marks come from the task
  queue, which every window receives.

## Tests

- Core: `handlers::chat::tests::stop_ends_only_the_native_chat_it_names` (two built-in chats at
  once from one window; a Stop with no name ends neither, a Stop by name ends that chat and the
  other runs on).
- Window: `chat-streaming.integration.test.tsx` (an empty chat takes no other chat's pushes and its
  Stop sends nothing; a chat on screen ignores another chat's end, error and queued message),
  `nativeChat.test.tsx` (an empty chat takes only the records of the chat it is starting),
  `SessionContext.test.tsx` (the mode message names its chat).
